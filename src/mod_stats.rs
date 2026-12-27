//! Mod: listening statistics. Every song that counts as played is appended
//! to a small file of its own, one line each, so the figures reach further
//! back than the 500 plays the history keeps. It never leaves the computer.
//! The whole history Spotify hands over on request can be read in as well.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Play {
    /// When it was played, in Unix seconds.
    pub at: i64,
    pub uri: String,
    pub song: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(default)]
    pub album: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    pub ms: u32,
}

impl Play {
    pub fn of(track: &crate::api::models::Track, at: i64) -> Self {
        let artist = track.artists.first();
        let album = track.album.as_ref();
        Self {
            at,
            uri: track.uri.clone(),
            song: track.name.clone(),
            artist: artist.map(|artist| artist.name.clone()).unwrap_or_default(),
            artist_id: artist.and_then(|artist| artist.id.clone()),
            album: album.map(|album| album.name.clone()).unwrap_or_default(),
            image: album
                .and_then(|album| album.images.last())
                .map(|image| image.url.clone()),
            ms: track.duration_ms,
        }
    }
}

/// The span the page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Span {
    Week,
    #[default]
    Month,
    HalfYear,
    /// The longest Spotify's own rankings reach.
    Year,
    All,
}

pub const DAY: i64 = 86_400;

impl Span {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Week, "7 días"),
        (Self::Month, "4 semanas"),
        (Self::HalfYear, "6 meses"),
        (Self::Year, "1 año"),
        (Self::All, "Siempre"),
    ];

    pub fn days(self) -> Option<i64> {
        match self {
            Self::Week => Some(7),
            Self::Month => Some(28),
            Self::HalfYear => Some(182),
            Self::Year => Some(365),
            Self::All => None,
        }
    }

    fn since(self, now: i64) -> i64 {
        self.days().map_or(i64::MIN, |days| now - days * DAY)
    }

    /// The span of Spotify's own rankings that comes closest. It ranks no
    /// single week, and nothing further back than a year.
    pub fn period(self) -> crate::model::TopPeriod {
        use crate::model::TopPeriod;
        match self {
            Self::Week | Self::Month => TopPeriod::ShortTerm,
            Self::HalfYear => TopPeriod::MediumTerm,
            Self::Year | Self::All => TopPeriod::LongTerm,
        }
    }
}

/// One row of a ranking.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub detail: String,
    pub image: Option<String>,
    /// A song's URI, or an artist's ID.
    pub target: Option<String>,
    pub plays: u32,
    pub minutes: u32,
}

/// One bar of the listening chart: a day, a week, a month or a year.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bar {
    pub label: String,
    pub minutes: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// The figures are stats.fm's, which also says the three below.
    pub stats_fm: bool,
    /// Genres and their share of the whole.
    pub genres: Vec<(String, f32)>,
    /// Decades the albums came out in, and their share.
    pub decades: Vec<(u32, f32)>,
    /// How well known each artist is, up to 100.
    pub fame: Vec<(String, u32)>,
    pub plays: u32,
    pub minutes: u32,
    pub songs: u32,
    pub artists: u32,
    pub albums: u32,
    /// Days with some listening.
    pub days: u32,
    /// Minutes in the span just before, of the same length, once the counting
    /// reaches that far.
    pub before: Option<u32>,
    pub top_songs: Vec<Row>,
    pub top_artists: Vec<Row>,
    pub top_albums: Vec<Row>,
    /// Artists never heard before the span, most played first.
    pub found: Vec<Row>,
    pub found_count: u32,
    /// Plays per hour of the day, local time.
    pub hours: [u32; 24],
    /// Minutes per weekday, Monday first.
    pub weekdays: [u32; 7],
    pub bars: Vec<Bar>,
    /// The day listened to the most: a local day number and its minutes.
    pub best_day: Option<(i64, u32)>,
    /// The song played the most in one day, that day and how many times.
    pub on_repeat: Option<(Row, i64, u32)>,
}

/// What does not depend on the span.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Always {
    /// Minutes of each of the last 53 weeks' days, the last one today.
    pub calendar: Vec<u32>,
    pub today: i64,
    /// Days in a row with music up to today, and the longest such run.
    pub streak: u32,
    pub best_streak: u32,
    pub first: Option<(Row, i64)>,
}

/// What reading a file of Spotify's own came to.
type Imported = Result<Vec<Play>, String>;

#[derive(Default)]
pub struct Stats {
    /// What stats.fm knows, for whoever has an account there.
    pub fm: crate::mod_statsfm::StatsFm,
    /// Counted by this program, and what Spotify says was just played
    /// elsewhere.
    plays: Vec<Play>,
    /// From the history Spotify hands over on request, oldest first.
    imported: Vec<Play>,
    file: Option<PathBuf>,
    /// The saved import is read the first time the page opens.
    asked: bool,
    reading: Option<std::sync::mpsc::Receiver<Option<Imported>>>,
    pub import_error: Option<String>,
    version: u64,
}

impl Stats {
    /// Reads the file, or starts it with the plays the history still holds.
    pub fn load(path: &Path, history: &[crate::api::models::PlayHistory]) -> Self {
        let mut stats = Self {
            file: Some(path.to_path_buf()),
            fm: crate::mod_statsfm::StatsFm::load(path.with_file_name("mod-statsfm.json")),
            ..Self::default()
        };
        if let Ok(text) = std::fs::read_to_string(path) {
            stats.plays = read_lines(&text);
        } else {
            let mut old: Vec<Play> = history.iter().filter_map(of_history).collect();
            old.sort_by_key(|play| play.at);
            for play in old {
                stats.record(play);
            }
        }
        stats
    }

    pub fn record(&mut self, play: Play) {
        if let Some(path) = &self.file
            && let Ok(line) = serde_json::to_string(&play)
        {
            let written = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut file| writeln!(file, "{line}"));
            if let Err(error) = written {
                log::warn!("listening statistics not written: {error}");
            }
        }
        self.plays.push(play);
        self.version += 1;
    }

    /// Adds what Spotify says was played lately, on the phone for one, unless
    /// it was counted already. Spotify dates a play at its end; here it is
    /// dated once it counts, so the same play can be a whole song apart.
    pub fn absorb(&mut self, recent: &[crate::api::models::PlayHistory]) {
        let mut fresh: Vec<Play> = recent.iter().filter_map(of_history).collect();
        fresh.sort_by_key(|play| play.at);
        for play in fresh {
            let apart = i64::from(play.ms / 1000) + 60;
            let known = self.plays.iter().rev().take(2_000).any(|held| {
                (held.at - play.at).abs() <= apart
                    && (held.uri == play.uri
                        || (held.song == play.song && held.artist == play.artist))
            });
            if !known {
                self.record(play);
            }
        }
    }

    /// Changes whenever what is counted does.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn len(&self) -> usize {
        self.all().count()
    }

    pub fn is_empty(&self) -> bool {
        self.plays.is_empty() && self.imported.is_empty()
    }

    pub fn has_import(&self) -> bool {
        !self.imported.is_empty()
    }

    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// Everything counted. Spotify's own history knows every device, so where
    /// it reaches, only it counts.
    fn all(&self) -> impl Iterator<Item = &Play> {
        let reach = self
            .imported
            .first()
            .zip(self.imported.last())
            .map(|(first, last)| first.at..=last.at + 60);
        self.imported.iter().chain(
            self.plays
                .iter()
                .filter(move |play| reach.as_ref().is_none_or(|reach| !reach.contains(&play.at))),
        )
    }

    /// When the first play counted here was, in Unix seconds.
    pub fn first(&self) -> Option<i64> {
        self.all().map(|play| play.at).min()
    }

    fn import_file(&self) -> Option<PathBuf> {
        Some(
            self.file
                .as_ref()?
                .with_file_name("mod-stats-spotify.jsonl"),
        )
    }

    /// Takes in what the reading thread has finished, and starts reading the
    /// saved import the first time. Called while the page shows.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.fm.poll();
        if let Some(reading) = &self.reading {
            use std::sync::mpsc::TryRecvError;
            match reading.try_recv() {
                Ok(answer) => {
                    self.reading = None;
                    match answer {
                        Some(Ok(plays)) => {
                            self.imported = plays;
                            self.import_error = None;
                            self.version += 1;
                        }
                        Some(Err(error)) => self.import_error = Some(error),
                        None => {}
                    }
                }
                Err(TryRecvError::Disconnected) => self.reading = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if !std::mem::replace(&mut self.asked, true)
            && let Some(file) = self.import_file()
            && file.exists()
        {
            self.start(ctx, move || {
                std::fs::read_to_string(&file)
                    .ok()
                    .map(|text| Ok(read_lines(&text)))
            });
        }
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        read: impl FnOnce() -> Option<Imported> + Send + 'static,
    ) {
        let (answer, reading) = std::sync::mpsc::channel();
        self.reading = Some(reading);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = answer.send(read());
            ctx.request_repaint();
        });
    }

    /// Asks for the file Spotify sends with an account's whole history, and
    /// keeps what it holds. Nothing is uploaded anywhere.
    pub fn choose_import(&mut self, ctx: &egui::Context) {
        if self.is_reading() {
            return;
        }
        let Some(target) = self.import_file() else {
            return;
        };
        let held = self.imported.clone();
        // Built on the UI thread, as the other pickers are.
        let chosen = rfd::AsyncFileDialog::new()
            .set_title("Elige el archivo que te mandó Spotify")
            .add_filter("Tus datos de Spotify", &["zip", "json"])
            .pick_files();
        self.import_error = None;
        self.start(ctx, move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()?;
            let files = runtime.block_on(chosen)?;
            let paths: Vec<_> = files.iter().map(|file| file.path().to_path_buf()).collect();
            Some(import(&paths, held, &target))
        });
    }

    pub fn always(&self, now: i64, day: impl Fn(i64) -> i64) -> Always {
        let today = day(now);
        let mut minutes: HashMap<i64, u64> = HashMap::new();
        let mut first: Option<&Play> = None;
        for play in self.all() {
            *minutes.entry(day(play.at)).or_default() += u64::from(play.ms);
            if first.is_none_or(|held| play.at < held.at) {
                first = Some(play);
            }
        }
        Always {
            first: first.map(|play| (row(play, Kind::Song, 1, u64::from(play.ms)), play.at)),
            ..always_of(&minutes, today)
        }
    }

    pub fn summary(
        &self,
        span: Span,
        now: i64,
        day: impl Fn(i64) -> i64,
        hour: impl Fn(i64) -> usize,
    ) -> Summary {
        let since = span.since(now);
        let first = self.first().unwrap_or(now);
        let mut summary = Summary::default();
        let mut songs = Tally::default();
        let mut artists = Tally::default();
        let mut albums = Tally::default();
        let mut days: HashMap<i64, u64> = HashMap::new();
        let mut repeats: HashMap<(i64, (&str, &str)), (u32, &Play)> = HashMap::new();
        let mut known: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let (mut ms, mut before) = (0u64, 0u64);
        let earlier = span.days().map(|days| since - days * DAY);
        for play in self.all() {
            if play.at < since {
                known.insert(&play.artist);
                if earlier.is_some_and(|earlier| play.at >= earlier) {
                    before += u64::from(play.ms);
                }
                continue;
            }
            summary.plays += 1;
            ms += u64::from(play.ms);
            summary.hours[hour(play.at).min(23)] += 1;
            let today = day(play.at);
            *days.entry(today).or_default() += u64::from(play.ms);
            let song = (play.artist.as_str(), play.song.as_str());
            songs.add(song, play);
            artists.add((play.artist.as_str(), ""), play);
            if !play.album.is_empty() {
                albums.add((play.artist.as_str(), play.album.as_str()), play);
            }
            repeats.entry((today, song)).or_insert((0, play)).0 += 1;
        }
        summary.minutes = (ms / 60_000) as u32;
        summary.songs = songs.0.len() as u32;
        summary.artists = artists.0.len() as u32;
        summary.albums = albums.0.len() as u32;
        summary.days = days.len() as u32;
        summary.before = earlier
            .filter(|earlier| first <= *earlier)
            .map(|_| (before / 60_000) as u32);
        let mut weekdays = [0u64; 7];
        for (day, ms) in &days {
            weekdays[weekday(*day)] += ms;
        }
        summary.weekdays = weekdays.map(|ms| (ms / 60_000) as u32);
        summary.best_day = days
            .iter()
            .max_by_key(|(day, ms)| (**ms, **day))
            .map(|(day, ms)| (*day, (ms / 60_000) as u32));
        summary.on_repeat = repeats
            .into_iter()
            .max_by_key(|((day, _), (times, play))| (*times, *day, play.at))
            .filter(|(_, (times, _))| *times > 1)
            .map(|((day, _), (times, play))| (row(play, Kind::Song, times, 0), day, times));
        summary.bars = bars(span, day(now), day(first), &days);
        // Nothing can be new when there is nothing older to compare with.
        if !known.is_empty() {
            let found = Tally(
                artists
                    .0
                    .iter()
                    .filter(|((artist, _), _)| !known.contains(artist))
                    .map(|(key, held)| (*key, *held))
                    .collect(),
            );
            summary.found_count = found.0.len() as u32;
            summary.found = found.top(Kind::Artist, 12);
        }
        summary.top_songs = songs.top(Kind::Song, 100);
        summary.top_artists = artists.top(Kind::Artist, 100);
        summary.top_albums = albums.top(Kind::Album, 100);
        summary
    }
}

/// The calendar and the runs of days, from the milliseconds of each day.
pub(crate) fn always_of(days: &HashMap<i64, u64>, today: i64) -> Always {
    // Whole weeks, so the calendar's columns start on Mondays.
    let start = today - weekday(today) as i64 - 52 * 7;
    let calendar = (start..=today)
        .map(|day| (days.get(&day).copied().unwrap_or(0) / 60_000) as u32)
        .collect();
    let mut listened: Vec<i64> = days
        .iter()
        .filter(|(_, ms)| **ms > 0)
        .map(|(day, _)| *day)
        .collect();
    listened.sort_unstable();
    let (mut run, mut best, mut last) = (0u32, 0u32, i64::MIN);
    for day in listened {
        run = if last.checked_add(1) == Some(day) {
            run + 1
        } else {
            1
        };
        best = best.max(run);
        last = day;
    }
    Always {
        calendar,
        today,
        // Today may still be silent without breaking the run.
        streak: if last >= today - 1 { run } else { 0 },
        best_streak: best,
        first: None,
    }
}

/// Plays, milliseconds and the last play of each thing counted. A song is
/// its artist and name, so the single and the album's copy count as one.
#[derive(Default)]
struct Tally<'a>(HashMap<(&'a str, &'a str), (u32, u64, &'a Play)>);

#[derive(Clone, Copy)]
enum Kind {
    Song,
    Artist,
    Album,
}

impl<'a> Tally<'a> {
    fn add(&mut self, key: (&'a str, &'a str), play: &'a Play) {
        if key.0.is_empty() {
            return;
        }
        let held = self.0.entry(key).or_insert((0, 0, play));
        held.0 += 1;
        held.1 += u64::from(play.ms);
        // A cover beats a later play without one.
        if (play.image.is_some(), play.at) >= (held.2.image.is_some(), held.2.at) {
            held.2 = play;
        }
    }

    /// Most played first; between equals, the one heard for longer, and then
    /// the one heard last.
    fn top(self, kind: Kind, count: usize) -> Vec<Row> {
        let mut rows: Vec<_> = self.0.into_values().collect();
        rows.sort_by(|a, b| (b.0, b.1, b.2.at).cmp(&(a.0, a.1, a.2.at)));
        rows.into_iter()
            .take(count)
            .map(|(plays, ms, play)| row(play, kind, plays, ms))
            .collect()
    }
}

fn row(play: &Play, kind: Kind, plays: u32, ms: u64) -> Row {
    let (name, detail, target) = match kind {
        Kind::Song => (
            &play.song,
            play.artist.clone(),
            Some(play.uri.clone()).filter(|uri| !uri.is_empty()),
        ),
        Kind::Artist => (&play.artist, String::new(), play.artist_id.clone()),
        Kind::Album => (&play.album, play.artist.clone(), None),
    };
    Row {
        name: name.clone(),
        detail,
        image: play.image.clone(),
        target,
        plays,
        minutes: (ms / 60_000) as u32,
    }
}

/// Monday is 0. Day 0 was a Thursday.
pub fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

fn date(day: i64) -> jiff::civil::Date {
    jiff::civil::Date::constant(1970, 1, 1)
        .checked_add(jiff::Span::new().days(day.clamp(-100_000, 100_000)))
        .unwrap_or_default()
}

/// The chart: days for a week or a month, weeks for half a year, months for a
/// year and, for ever, months or years, whichever fit.
pub(crate) fn bars(span: Span, today: i64, first: i64, days: &HashMap<i64, u64>) -> Vec<Bar> {
    let minutes = |from: i64, to: i64| {
        (from..=to)
            .map(|day| days.get(&day).copied().unwrap_or(0))
            .sum::<u64>()
            / 60_000
    };
    let bar = |label: String, minutes: u64| Bar {
        label,
        minutes: minutes as u32,
    };
    match span {
        Span::Week | Span::Month => {
            let count = span.days().unwrap_or(28);
            (today - count + 1..=today)
                .map(|day| bar(day_name(day), minutes(day, day)))
                .collect()
        }
        Span::HalfYear => (0..26)
            .rev()
            .map(|week| {
                let last = today - week * 7;
                bar(
                    format!("Semana del {}", day_name(last - 6)),
                    minutes(last - 6, last),
                )
            })
            .collect(),
        Span::Year | Span::All => {
            let end = date(today);
            let start = if span == Span::Year {
                end.checked_sub(jiff::Span::new().months(11)).unwrap_or(end)
            } else {
                date(first.min(today))
            };
            let index =
                |date: jiff::civil::Date| i64::from(date.year()) * 12 + i64::from(date.month()) - 1;
            let months = index(end) - index(start) + 1;
            let by_year = months > 36;
            let mut sums: HashMap<i64, u64> = HashMap::new();
            for (day, ms) in days {
                let month = index(date(*day));
                *sums
                    .entry(if by_year { month.div_euclid(12) } else { month })
                    .or_default() += ms;
            }
            let range = if by_year {
                index(start).div_euclid(12)..=index(end).div_euclid(12)
            } else {
                index(start)..=index(end)
            };
            range
                .map(|at| {
                    let label = if by_year {
                        at.to_string()
                    } else {
                        format!(
                            "{} de {}",
                            MONTHS[at.rem_euclid(12) as usize],
                            at.div_euclid(12)
                        )
                    };
                    bar(label, sums.get(&at).copied().unwrap_or(0) / 60_000)
                })
                .collect()
        }
    }
}

fn of_history(play: &crate::api::models::PlayHistory) -> Option<Play> {
    let at = play.played_at.as_deref()?.parse::<jiff::Timestamp>().ok()?;
    Some(Play::of(&play.track, at.as_second()))
}

/// A line cut short by a power cut is skipped, not the file.
fn read_lines(text: &str) -> Vec<Play> {
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// Reads Spotify's own files, joins them with an earlier import and saves
/// the result.
fn import(paths: &[PathBuf], held: Vec<Play>, target: &Path) -> Imported {
    let mut plays = Vec::new();
    for path in paths {
        let zipped = path
            .extension()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("zip"));
        if zipped {
            let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
            let mut archive = zip::ZipArchive::new(file)
                .map_err(|_| "Ese .zip no se puede abrir. Prueba a descargarlo otra vez.")?;
            for index in 0..archive.len() {
                let Ok(mut entry) = archive.by_index(index) else {
                    continue;
                };
                let ours = entry
                    .name()
                    .is_ok_and(|name| name.ends_with(".json") && name.contains("History"));
                if !ours {
                    continue;
                }
                let mut text = String::new();
                if std::io::Read::read_to_string(&mut entry, &mut text).is_ok() {
                    plays.extend(spotify_file(&text));
                }
            }
        } else if let Ok(text) = std::fs::read_to_string(path) {
            plays.extend(spotify_file(&text));
        }
    }
    if plays.is_empty() {
        return Err(
            "Ahí no hay ningún historial de Spotify. Tiene que ser el .zip que manda \
                    Spotify, sin descomprimir, o los archivos Streaming_History_Audio."
                .into(),
        );
    }
    plays.extend(held);
    plays.sort_by(|a, b| (a.at, &a.song).cmp(&(b.at, &b.song)));
    plays.dedup_by(|a, b| a.at == b.at && a.song == b.song && a.artist == b.artist);
    let mut text = String::new();
    for play in &plays {
        if let Ok(line) = serde_json::to_string(play) {
            text.push_str(&line);
            text.push('\n');
        }
    }
    // Written aside and renamed, so a power cut leaves the old one whole.
    let aside = target.with_extension("tmp");
    std::fs::write(&aside, text)
        .and_then(|()| std::fs::rename(&aside, target))
        .map_err(|error| format!("No se ha podido guardar: {error}"))?;
    Ok(plays)
}

/// One file of the history Spotify sends: the full one, with a song's URI
/// and seconds, or the short one of the last year. Under 30 seconds is a
/// skip, as it is for Spotify.
fn spotify_file(text: &str) -> Vec<Play> {
    #[derive(Deserialize)]
    struct Entry {
        ts: Option<String>,
        ms_played: Option<u64>,
        master_metadata_track_name: Option<String>,
        master_metadata_album_artist_name: Option<String>,
        master_metadata_album_album_name: Option<String>,
        spotify_track_uri: Option<String>,
        #[serde(rename = "endTime")]
        end_time: Option<String>,
        #[serde(rename = "artistName")]
        artist_name: Option<String>,
        #[serde(rename = "trackName")]
        track_name: Option<String>,
        #[serde(rename = "msPlayed")]
        short_ms: Option<u64>,
    }
    let entries: Vec<Entry> = serde_json::from_str(text).unwrap_or_default();
    entries
        .into_iter()
        .filter_map(|entry| {
            let ms = entry.ms_played.or(entry.short_ms)?;
            if ms < 30_000 {
                return None;
            }
            let end = match (&entry.ts, &entry.end_time) {
                (Some(ts), _) => ts.parse::<jiff::Timestamp>().ok()?,
                (None, Some(end)) => format!("{}:00Z", end.replace(' ', "T"))
                    .parse::<jiff::Timestamp>()
                    .ok()?,
                _ => return None,
            };
            Some(Play {
                at: end.as_second() - (ms / 1000) as i64,
                uri: entry.spotify_track_uri.unwrap_or_default(),
                song: entry.master_metadata_track_name.or(entry.track_name)?,
                artist: entry
                    .master_metadata_album_artist_name
                    .or(entry.artist_name)?,
                artist_id: None,
                album: entry.master_metadata_album_album_name.unwrap_or_default(),
                image: None,
                ms: u32::try_from(ms).unwrap_or(u32::MAX),
            })
        })
        .collect()
}

const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

/// "22 de diciembre", from a local day number.
pub fn day_name(day: i64) -> String {
    let date = date(day);
    format!("{} de {}", date.day(), MONTHS[date.month() as usize - 1])
}

/// The same with its year, for days that may be long gone.
pub fn long_day_name(day: i64) -> String {
    format!("{} de {}", day_name(day), date(day).year())
}

/// A Unix time moved to what a clock here showed then.
fn local(at: i64) -> i64 {
    at + jiff::Timestamp::from_second(at)
        .map(|time| i64::from(jiff::tz::TimeZone::system().to_offset(time).seconds()))
        .unwrap_or(0)
}

/// The local day a Unix time falls in, counted from 1970.
pub fn local_day(at: i64) -> i64 {
    local(at).div_euclid(DAY)
}

/// The year a Unix time falls in, in UTC.
pub(crate) fn year(at: i64) -> i32 {
    date(at.div_euclid(DAY)).year().into()
}

/// The local hour a Unix time falls in.
pub fn local_hour(at: i64) -> usize {
    (local(at).rem_euclid(DAY) / 3_600) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(at: i64, song: &str, artist: &str) -> Play {
        Play {
            at,
            uri: format!("spotify:track:{song}"),
            song: song.into(),
            artist: artist.into(),
            artist_id: Some(artist.into()),
            album: format!("Lo mejor de {artist}"),
            image: None,
            ms: 180_000,
        }
    }

    fn utc(at: i64) -> i64 {
        at.div_euclid(DAY)
    }

    fn folder() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("spotifast-stats-{:016x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn ranks_songs_artists_and_albums_within_the_span() {
        let mut stats = Stats::default();
        let now = 500 * DAY + 3_600;
        stats.record(play(1, "old", "Z"));
        stats.record(play(now - 300 * DAY, "lastyear", "Z"));
        stats.record(play(now - 50, "a", "X"));
        stats.record(play(now - 40, "b", "X"));
        stats.record(play(now - 30, "b", "X"));
        stats.record(play(now - 20, "c", "Y"));
        let month = stats.summary(Span::Month, now, utc, |_| 21);
        assert_eq!((month.plays, month.minutes, month.songs), (4, 12, 3));
        assert_eq!(month.top_songs[0].name, "b");
        assert_eq!(month.top_songs[1].name, "c", "equals: the one heard last");
        assert_eq!(
            (month.top_artists[0].plays, month.top_artists[0].minutes),
            (3, 9)
        );
        assert_eq!(month.top_albums[0].name, "Lo mejor de X");
        assert_eq!(month.hours[21], 4);
        assert_eq!(month.before, Some(0), "it was counting by then");
        assert_eq!(month.found_count, 2, "X and Y are new, Z is not");
        assert_eq!(month.on_repeat.as_ref().unwrap().2, 2);
        assert_eq!(month.bars.len(), 28);
        assert_eq!(month.bars.last().unwrap().minutes, 12);
        assert_eq!(
            stats.summary(Span::HalfYear, now, utc, |_| 0).bars.len(),
            26
        );
        let year = stats.summary(Span::Year, now, utc, |_| 0);
        assert_eq!((year.plays, year.bars.len(), year.before), (5, 12, None));
        let all = stats.summary(Span::All, now, utc, |_| 0);
        assert_eq!((all.plays, all.found_count), (6, 0));
        assert_eq!(all.bars.iter().map(|bar| bar.minutes).sum::<u32>(), 18);
    }

    #[test]
    fn counts_days_in_a_row() {
        let mut stats = Stats::default();
        let now = 1_000 * DAY + 10;
        for day in [990, 991, 992, 993, 997, 998, 999] {
            stats.record(play(day * DAY + 5, "a", "X"));
        }
        let always = stats.always(now, utc);
        assert_eq!((always.streak, always.best_streak), (3, 4));
        assert_eq!(always.first.as_ref().unwrap().1, 990 * DAY + 5);
        assert_eq!(always.calendar.len(), 52 * 7 + weekday(1_000) + 1);
        assert_eq!(always.calendar.iter().sum::<u32>(), 21);
        let later = stats.always(now + 2 * DAY, utc);
        assert_eq!(later.streak, 0, "yesterday was silent");
    }

    #[test]
    fn names_days_and_weekdays() {
        assert_eq!(weekday(0), 3, "1 January 1970 was a Thursday");
        assert_eq!(long_day_name(20_810), "23 de diciembre de 2026");
        assert_eq!(weekday(20_810), 2);
    }

    #[test]
    fn a_broken_line_loses_only_itself() {
        let dir = folder();
        let path = dir.join("mod-stats.jsonl");
        let mut stats = Stats::load(&path, &[]);
        stats.record(play(1, "a", "X"));
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut file| writeln!(file, "{{\"at\":2,\"uri\""))
            .unwrap();
        Stats::load(&path, &[]).record(play(3, "b", "Y"));
        assert_eq!(Stats::load(&path, &[]).len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_play_spotify_reports_is_counted_once() {
        let heard = |name: &str, at: &str| crate::api::models::PlayHistory {
            track: crate::api::models::Track {
                name: name.into(),
                uri: format!("spotify:track:{name}"),
                duration_ms: 200_000,
                artists: vec![Default::default()],
                ..Default::default()
            },
            played_at: Some(at.into()),
            context: None,
        };
        let mut stats = Stats::default();
        // Counted here 30 seconds in; Spotify dates it at its end.
        let end: jiff::Timestamp = "2026-12-23T10:03:20Z".parse().unwrap();
        stats.record(Play {
            artist: String::new(),
            ..play(end.as_second() - 170, "a", "")
        });
        let recent = [
            heard("b", "2026-12-23T11:00:00Z"),
            heard("a", "2026-12-23T10:03:20Z"),
        ];
        stats.absorb(&recent);
        assert_eq!(stats.len(), 2, "only the one from the phone is new");
        stats.absorb(&recent);
        assert_eq!(stats.len(), 2);
        stats.absorb(&[heard("a", "2026-12-23T10:30:00Z")]);
        assert_eq!(stats.len(), 3, "the same song later is another play");
    }

    #[test]
    fn reads_the_history_spotify_sends() {
        let dir = folder();
        let full = r#"[
          {"ts":"2024-03-01T20:03:00Z","ms_played":180000,"master_metadata_track_name":"Uno","master_metadata_album_artist_name":"X","master_metadata_album_album_name":"Disco","spotify_track_uri":"spotify:track:1","episode_name":null},
          {"ts":"2024-03-01T20:03:10Z","ms_played":9000,"master_metadata_track_name":"Saltada","master_metadata_album_artist_name":"X","master_metadata_album_album_name":"Disco","spotify_track_uri":"spotify:track:2"},
          {"ts":"2024-03-02T20:03:00Z","ms_played":2400000,"master_metadata_track_name":null,"master_metadata_album_artist_name":null,"master_metadata_album_album_name":null,"spotify_track_uri":null,"episode_name":"Un podcast"}]"#;
        let short = r#"[{"endTime":"2024-05-01 08:10","artistName":"Y","trackName":"Dos","msPlayed":200000}]"#;
        let zipped = dir.join("my_spotify_data.zip");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&zipped).unwrap());
        for (name, text) in [
            (
                "Spotify Extended Streaming History/Streaming_History_Audio_2024_1.json",
                full,
            ),
            ("Spotify Account Data/StreamingHistory_music_0.json", short),
            ("Spotify Account Data/Userdata.json", "[]"),
        ] {
            archive
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            archive.write_all(text.as_bytes()).unwrap();
        }
        archive.finish().unwrap();
        let target = dir.join("mod-stats-spotify.jsonl");
        let plays = import(std::slice::from_ref(&zipped), Vec::new(), &target).unwrap();
        assert_eq!(plays.len(), 2, "no skips and no podcasts");
        assert_eq!(
            (plays[0].song.as_str(), plays[1].artist.as_str()),
            ("Uno", "Y")
        );
        // Again, with the first import held: nothing is counted twice.
        let again = import(&[zipped], plays, &target).unwrap();
        assert_eq!(again.len(), 2);
        assert_eq!(
            read_lines(&std::fs::read_to_string(&target).unwrap()),
            again
        );
        assert!(import(&[dir.join("nada.json")], again.clone(), &target).is_err());

        // Where Spotify's history reaches, what was counted here gives way.
        let mut stats = Stats::default();
        stats.record(play(again[0].at + 30, "Uno", "X"));
        stats.record(play(again[1].at + 40 * DAY, "Tres", "Z"));
        stats.imported = again;
        assert_eq!(stats.len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }
}
