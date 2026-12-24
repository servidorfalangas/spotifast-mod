//! Mod: a Spotify user's public profile, the listener's own or a friend's:
//! name, photo, public playlists, recent artists and who they follow. Read
//! through the playback session from the view that Spotify's own apps show.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub name: String,
    pub image: Option<String>,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    pub playlist_count: Option<u64>,
    /// Artists played lately, when the user shares them.
    pub artists: Vec<Entry>,
    pub playlists: Vec<Entry>,
    /// People and artists; `None` when Spotify did not say.
    pub follows: Option<Vec<Entry>>,
    pub followed_by: Option<Vec<Entry>>,
}

/// A playlist, an artist or a person on the profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub uri: String,
    pub name: String,
    pub image: Option<String>,
    pub followers: Option<u64>,
}

/// The id in `spotify:user:<id>`.
pub fn user_of(uri: &str) -> Option<&str> {
    uri.strip_prefix("spotify:user:")
        .and_then(|rest| rest.split(':').next())
        .filter(|id| !id.is_empty())
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn image(value: &Value) -> Option<String> {
    let reference = value.as_str()?;
    // A playlist without a cover of its own: four albums' covers in one.
    if let Some(covers) = reference.strip_prefix("spotify:mosaic:") {
        return Some(format!(
            "https://mosaic.scdn.co/300/{}",
            covers.replace(':', "")
        ));
    }
    match reference.strip_prefix("spotify:image:") {
        Some(file) => Some(format!("https://i.scdn.co/image/{file}")),
        None => reference
            .starts_with("https://")
            .then(|| reference.to_string()),
    }
}

fn entries(value: &Value) -> Vec<Entry> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let uri = text(&item["uri"])?;
            Some(Entry {
                // Some people have no name of their own, only an id.
                name: text(&item["name"]).or_else(|| user_of(&uri).map(str::to_string))?,
                image: image(&item["image_url"]),
                followers: item["followers_count"].as_u64(),
                uri,
            })
        })
        .collect()
}

pub fn parse(
    id: &str,
    profile: &Value,
    follows: Option<&Value>,
    followed_by: Option<&Value>,
) -> Profile {
    let people = |list: Option<&Value>| Some(entries(list?.get("profiles")?));
    Profile {
        name: text(&profile["name"]).unwrap_or_else(|| id.to_string()),
        image: image(&profile["image_url"]),
        followers: profile["followers_count"].as_u64(),
        following: profile["following_count"].as_u64(),
        playlist_count: profile["total_public_playlists_count"].as_u64(),
        artists: entries(&profile["recently_played_artists"]),
        playlists: entries(&profile["public_playlists"]),
        follows: people(follows),
        followed_by: people(followed_by),
    }
}

/// Why a profile did not come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Another profile was opened meanwhile.
    Left,
    /// Spotify kept answering that these are too many requests.
    Limited,
    Other,
}

/// How long to wait before asking again each time Spotify says that these are
/// too many requests: it does not say how long.
const WAITS: [u64; 9] = [1, 2, 3, 5, 8, 10, 10, 10, 10];

/// Spotify allows few of these requests, whatever they are for, and the
/// Listening activity alone wants one for each friend. So they go one at a
/// time, and names give way to a profile that is being opened.
static PACE: tokio::sync::Mutex<Pace> = tokio::sync::Mutex::const_new(Pace::new());
/// Profiles being read for a page.
static PAGES: AtomicUsize = AtomicUsize::new(0);
/// The last profile asked for, which is the one on screen.
static LAST: AtomicU64 = AtomicU64::new(0);

struct Pace {
    last: Option<Instant>,
    /// Names wait until then after Spotify complained.
    rest: Option<Instant>,
    /// When the current run of names began: the Listening activity waits for
    /// them, so what is left goes in its next refresh.
    run: Option<Instant>,
}

impl Pace {
    const GAP: Duration = Duration::from_millis(150);
    const REST: Duration = Duration::from_secs(40);
    const RUN: Duration = Duration::from_secs(5);
    const BETWEEN_RUNS: Duration = Duration::from_secs(12);

    const fn new() -> Self {
        Self {
            last: None,
            rest: None,
            run: None,
        }
    }

    /// How long to hold the next request back.
    fn gap(&self, now: Instant) -> Duration {
        self.last.map_or(Duration::ZERO, |last| {
            Self::GAP.saturating_sub(now.saturating_duration_since(last))
        })
    }

    /// Whether a name may be asked for now.
    fn name(&mut self, now: Instant) -> bool {
        if self.rest.is_some_and(|until| now < until) {
            return false;
        }
        let run = self.run.map(|began| now.saturating_duration_since(began));
        match run {
            Some(run) if run < Self::RUN => true,
            Some(run) if run < Self::BETWEEN_RUNS => false,
            _ => {
                self.run = Some(now);
                true
            }
        }
    }

    fn answered(&mut self, now: Instant, limited: bool) {
        self.last = Some(now);
        self.rest = limited.then_some(now + Self::REST);
    }
}

/// Counts a page while it reads.
struct Reading;

impl Reading {
    fn begin() -> Self {
        PAGES.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        PAGES.fetch_sub(1, Ordering::Relaxed);
    }
}

/// One request, asked again while Spotify says there are too many and
/// `wanted` holds.
async fn ask<F, R>(what: &str, wanted: impl Fn() -> bool, request: F) -> Result<Value, Why>
where
    F: Fn() -> R,
    R: Future<Output = librespot_core::spclient::SpClientResult>,
{
    let mut waits = WAITS.iter();
    loop {
        if !wanted() {
            return Err(Why::Left);
        }
        let answer = {
            let mut pace = PACE.lock().await;
            tokio::time::sleep(pace.gap(Instant::now())).await;
            let answer = tokio::time::timeout(Duration::from_secs(20), request()).await;
            let limited = matches!(&answer, Ok(Err(error)) if is_limit(error));
            pace.answered(Instant::now(), limited);
            answer
        };
        match answer {
            Ok(Ok(bytes)) => {
                return serde_json::from_slice(&bytes).map_err(|error| {
                    log::warn!("{what}: {error}");
                    Why::Other
                });
            }
            Ok(Err(error)) if is_limit(&error) => {
                let Some(wait) = waits.next() else {
                    log::warn!("{what}: still too many requests, given up");
                    return Err(Why::Limited);
                };
                log::info!("{what}: too many requests, again in {wait} s");
                for _ in 0..wait * 4 {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    if !wanted() {
                        return Err(Why::Left);
                    }
                }
            }
            Ok(Err(error)) => {
                log::warn!("{what}: {error}");
                return Err(Why::Other);
            }
            Err(_) => {
                log::warn!("{what}: timed out");
                return Err(Why::Other);
            }
        }
    }
}

fn is_limit(error: &librespot_core::Error) -> bool {
    error.kind == librespot_core::error::ErrorKind::ResourceExhausted
}

/// Reads a profile and hands it over as soon as it is there, then again with
/// the people on it, which are two requests more and may be missing.
pub async fn read(
    session: &librespot_core::Session,
    id: &str,
    show: impl Fn(Result<Profile, Why>),
) {
    let turn = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    let _reading = Reading::begin();
    let user = urlencoding::encode(id);
    let client = session.spclient();
    let wanted = || LAST.load(Ordering::Relaxed) == turn;
    let what = format!("profile {id}");
    let answer = ask(&what, wanted, || {
        client.get_user_profile(&user, Some(200), Some(10))
    })
    .await;
    let raw = match answer {
        Ok(raw) => raw,
        Err(why) => return show(Err(why)),
    };
    let profile = parse(id, &raw, None, None);
    learn(id, Some(profile.name.clone()), profile.image.clone());
    show(Ok(profile.clone()));
    // Wanted even when another page is open: this one stays as it was read.
    let mut follows = None;
    if profile.following != Some(0) {
        let list = ask(&what, || true, || client.get_user_following(&user)).await;
        follows = list.ok();
    }
    let mut followed_by = None;
    if profile.followers != Some(0) {
        let list = ask(&what, || true, || client.get_user_followers(&user)).await;
        followed_by = list.ok();
    }
    if follows.is_some() || followed_by.is_some() {
        show(Ok(parse(id, &raw, follows.as_ref(), followed_by.as_ref())));
    }
}

// ---- names ------------------------------------------------------------------

/// How long a name and a photo are taken as they were.
const FRESH: Duration = Duration::from_secs(7 * 24 * 3600);

/// The name and photo behind a user id, kept between runs: asking for all of
/// them at each start is what used up Spotify's allowance.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub name: Option<String>,
    pub image: Option<String>,
    /// When it was read, in seconds since 1970.
    at: u64,
}

#[derive(Default)]
struct Names {
    file: Option<PathBuf>,
    held: BTreeMap<String, Known>,
}

static NAMES: Mutex<Names> = Mutex::new(Names {
    file: None,
    held: BTreeMap::new(),
});

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Names {
    fn load(file: PathBuf) -> Self {
        let held = std::fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        Self {
            file: Some(file),
            held,
        }
    }

    fn fresh(&self, id: &str, now: u64) -> bool {
        self.held
            .get(id)
            .is_some_and(|known| now.saturating_sub(known.at) < FRESH.as_secs())
    }

    /// Writes the file aside and swaps it in, off the interface's thread.
    fn save(&self) {
        let Some(file) = self.file.clone() else {
            return;
        };
        let written = serde_json::to_vec(&self.held)
            .map_err(std::io::Error::other)
            .and_then(|text| {
                let aside = file.with_extension("tmp");
                std::fs::write(&aside, text)?;
                std::fs::rename(&aside, &file)
            });
        if let Err(error) = written {
            log::warn!("people's names not saved: {error}");
        }
    }
}

/// Brings back the names of the last run.
pub fn open_names(file: PathBuf) {
    if let Ok(mut names) = NAMES.lock() {
        *names = Names::load(file);
    }
}

/// The account signed out: who it knows goes with it.
pub fn forget_names() {
    if let Ok(mut names) = NAMES.lock() {
        names.held.clear();
        if let Some(file) = &names.file {
            let _ = std::fs::remove_file(file);
        }
    }
}

pub fn known(id: &str) -> Option<Known> {
    NAMES.lock().ok()?.held.get(id).cloned()
}

fn learn(id: &str, name: Option<String>, image: Option<String>) {
    if let Ok(mut names) = NAMES.lock() {
        let at = now();
        names.held.insert(id.to_string(), Known { name, image, at });
        names.save();
    }
}

/// The turn to ask Spotify for one person's name. Dropped without an answer,
/// it takes it that there were too many requests.
pub struct NameTurn {
    pace: tokio::sync::MutexGuard<'static, Pace>,
    id: String,
    answered: bool,
}

impl NameTurn {
    pub fn done(mut self, name: Option<String>, image: Option<String>) {
        self.answered = true;
        learn(&self.id, name, image);
    }
}

impl Drop for NameTurn {
    fn drop(&mut self) {
        self.pace.answered(Instant::now(), !self.answered);
    }
}

/// Waits for the turn to ask for a name. `Err` has what is known already,
/// when that is recent or this is no time to ask.
pub async fn name_turn(id: &str) -> Result<NameTurn, Option<Known>> {
    let fresh = |id: &str| NAMES.lock().is_ok_and(|names| names.fresh(id, now()));
    if fresh(id) || PAGES.load(Ordering::Relaxed) > 0 {
        return Err(known(id));
    }
    let mut pace = PACE.lock().await;
    if fresh(id) || PAGES.load(Ordering::Relaxed) > 0 || !pace.name(Instant::now()) {
        return Err(known(id));
    }
    tokio::time::sleep(pace.gap(Instant::now())).await;
    Ok(NameTurn {
        pace,
        id: id.to_string(),
        answered: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_profile_and_the_people_on_it() {
        let profile = serde_json::json!({
            "uri": "spotify:user:ana", "name": "Ana", "image_url": "https://i.scdn.co/image/a",
            "followers_count": 12, "following_count": 3, "total_public_playlists_count": 1,
            "recently_played_artists": [{"uri": "spotify:artist:x", "name": "X"}],
            "public_playlists": [
                {"uri": "spotify:playlist:p", "name": "Gym", "image_url": "spotify:mosaic:ab:cd", "followers_count": 2},
                {"name": "sin enlace"}
            ]
        });
        let people = serde_json::json!({"profiles": [{"uri": "spotify:user:1234"}]});
        let read = parse("ana", &profile, Some(&people), None);
        assert_eq!((read.name.as_str(), read.followers), ("Ana", Some(12)));
        assert_eq!(read.playlists.len(), 1, "one without a link is left out");
        assert_eq!(
            read.playlists[0].image.as_deref(),
            Some("https://mosaic.scdn.co/300/abcd")
        );
        assert_eq!(read.follows.unwrap()[0].name, "1234");
        assert_eq!(read.followed_by, None);
        // A profile that says almost nothing still has a name.
        assert_eq!(parse("ana", &Value::Null, None, None).name, "ana");
        assert_eq!(user_of("spotify:user:ana"), Some("ana"));
        assert_eq!(user_of("spotify:artist:ana"), None);
    }

    #[test]
    fn names_go_in_short_runs_and_rest_when_spotify_complains() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut pace = Pace::new();
        assert_eq!(pace.gap(at(0)), Duration::ZERO);
        assert!(pace.name(at(0)));
        pace.answered(at(50), false);
        assert_eq!(pace.gap(at(100)), Duration::from_millis(100));
        assert!(pace.name(at(4_900)));
        // What is left waits for the next refresh, so the panel is not held.
        assert!(!pace.name(at(5_100)));
        assert!(pace.name(at(12_100)));
        pace.answered(at(12_200), true);
        assert!(!pace.name(at(50_000)));
        assert!(pace.name(at(52_300)));
    }

    #[test]
    fn names_are_kept_between_runs() {
        let file = std::env::temp_dir().join(format!("mod-names-{:016x}", rand::random::<u64>()));
        let mut names = Names::load(file.clone());
        let known = Known {
            name: Some("Ana".into()),
            image: None,
            at: 1_000,
        };
        names.held.insert("ana".into(), known.clone());
        names.save();
        let names = Names::load(file.clone());
        assert_eq!(names.held.get("ana"), Some(&known));
        assert!(names.fresh("ana", 2_000));
        assert!(!names.fresh("ana", 1_000 + FRESH.as_secs()));
        assert!(!names.fresh("iria", 2_000));
        std::fs::remove_file(file).unwrap();
    }

    fn too_many() -> librespot_core::spclient::SpClientResult {
        Err(librespot_core::Error::resource_exhausted("429"))
    }

    #[tokio::test(start_paused = true)]
    async fn a_profile_is_asked_for_again_until_spotify_gives_it() {
        let asked = AtomicUsize::new(0);
        let request = || {
            let count = asked.fetch_add(1, Ordering::Relaxed);
            async move {
                if count < 4 {
                    too_many()
                } else {
                    Ok(b"{}".as_slice().into())
                }
            }
        };
        assert!(ask("test", || true, request).await.is_ok());
        assert_eq!(asked.load(Ordering::Relaxed), 5);
        // Not for ever, and not once another profile is open.
        let given_up = ask("test", || true, || async { too_many() }).await;
        assert_eq!(given_up, Err(Why::Limited));
        let left = ask("test", || false, || async { too_many() }).await;
        assert_eq!(left, Err(Why::Left));
    }
}
