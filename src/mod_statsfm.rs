//! Mod: the listening statistics someone already has on stats.fm, read from
//! their public profile. It knows the years they imported there, so nothing
//! has to be asked of Spotify again. Only what the page shows is read, and
//! kept for half an hour. Nothing is written there, and no password is asked
//! for.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mod_stats::{Always, Row, Span, Summary, always_of, bars, weekday};

const SITE: &str = "https://api.stats.fm/api/v1";
const FRESH: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    /// What stats.fm calls the account in its addresses.
    pub id: String,
    pub name: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    account: Option<Account>,
    /// The offer at the top of the page was turned down.
    #[serde(default)]
    declined: bool,
}

/// Milliseconds listened on each local day.
type Days = HashMap<i64, u64>;

/// What stats.fm says of one span.
#[derive(Clone, Debug, Default, PartialEq)]
struct Part {
    plays: u32,
    ms: u64,
    songs: u32,
    artists: u32,
    albums: u32,
    hours: [u32; 24],
    top_songs: Vec<Row>,
    top_artists: Vec<Row>,
    top_albums: Vec<Row>,
    genres: Vec<(String, f32)>,
    decades: Vec<(u32, f32)>,
    fame: Vec<(String, u32)>,
}

enum Answer {
    Account(Result<Account, String>),
    Part(Span, Result<(Part, Option<Days>), String>),
}

pub struct StatsFm {
    file: Option<PathBuf>,
    saved: Saved,
    site: String,
    parts: HashMap<Span, (Arc<Part>, Instant)>,
    days: Option<(Arc<Days>, Instant)>,
    /// The span being read, and those that failed and when.
    busy: Option<Span>,
    failed: HashMap<Span, (String, Instant)>,
    connecting: bool,
    pub connect_error: Option<String>,
    /// What is being typed as the user.
    pub typed: String,
    /// Changes with the account, so a late answer about another is dropped.
    turn: u64,
    version: u64,
    channel: (Sender<(u64, Answer)>, Receiver<(u64, Answer)>),
}

impl Default for StatsFm {
    fn default() -> Self {
        Self {
            file: None,
            saved: Saved::default(),
            site: SITE.into(),
            parts: HashMap::new(),
            days: None,
            busy: None,
            failed: HashMap::new(),
            connecting: false,
            connect_error: None,
            typed: String::new(),
            turn: 0,
            version: 0,
            channel: channel(),
        }
    }
}

impl StatsFm {
    pub fn load(file: PathBuf) -> Self {
        let saved = std::fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        Self {
            file: Some(file),
            saved,
            ..Self::default()
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let written = serde_json::to_vec(&self.saved)
            .map_err(std::io::Error::other)
            .and_then(|text| std::fs::write(file, text));
        if let Err(error) = written {
            log::warn!("stats.fm account not saved: {error}");
        }
    }

    pub fn account(&self) -> Option<&Account> {
        self.saved.account.as_ref()
    }

    pub fn is_connecting(&self) -> bool {
        self.connecting
    }

    pub fn is_offered(&self) -> bool {
        self.saved.account.is_none() && !self.saved.declined
    }

    pub fn decline(&mut self) {
        self.saved.declined = true;
        self.save();
    }

    pub fn is_reading(&self, span: Span) -> bool {
        self.busy == Some(span)
    }

    pub fn error(&self, span: Span) -> Option<&str> {
        self.failed.get(&span).map(|(error, _)| error.as_str())
    }

    /// Changes whenever what is known does.
    pub fn version(&self) -> u64 {
        self.version
    }

    fn forget(&mut self) {
        self.turn += 1;
        self.version += 1;
        self.parts.clear();
        self.failed.clear();
        self.days = None;
        self.busy = None;
        self.connecting = false;
    }

    pub fn disconnect(&mut self) {
        self.forget();
        self.saved.account = None;
        // Whoever leaves does not need it offered again at the top.
        self.saved.declined = true;
        self.save();
    }

    /// Reads everything again.
    pub fn refresh(&mut self) {
        self.failed.clear();
        for (_, at) in self.parts.values_mut() {
            *at = Instant::now().checked_sub(FRESH).unwrap_or(*at);
        }
        if let Some((_, at)) = &mut self.days {
            *at = Instant::now().checked_sub(FRESH).unwrap_or(*at);
        }
    }

    /// Looks the account up; `spotify` is tried when nothing was typed,
    /// since stats.fm knows who signed in with Spotify by that name.
    pub fn connect(
        &mut self,
        spotify: Option<&str>,
        proxy: &crate::settings::ProxyConfig,
        ctx: &egui::Context,
    ) {
        if self.connecting {
            return;
        }
        let user = match user_of(&self.typed) {
            Some(user) => user,
            None if self.typed.trim().is_empty() && spotify.is_some() => {
                spotify.unwrap_or_default().to_string()
            }
            None => {
                self.connect_error =
                    Some("Escribe tu usuario de stats.fm o pega el enlace de tu perfil.".into());
                return;
            }
        };
        self.connecting = true;
        self.connect_error = None;
        self.ask(proxy, ctx, move |site| Answer::Account(site.account(&user)));
    }

    /// Reads a span unless it is known and recent. Called while the page
    /// shows, so what failed waits a while before it is tried again.
    pub fn want(&mut self, span: Span, proxy: &crate::settings::ProxyConfig, ctx: &egui::Context) {
        let Some(account) = &self.saved.account else {
            return;
        };
        let recent = |at: &Instant| at.elapsed() < FRESH;
        if self.busy.is_some()
            || self.parts.get(&span).is_some_and(|(_, at)| recent(at))
            || self
                .failed
                .get(&span)
                .is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(300))
        {
            return;
        }
        self.busy = Some(span);
        let user = account.id.clone();
        let days = !self.days.as_ref().is_some_and(|(_, at)| recent(at));
        let now = jiff::Timestamp::now().as_second();
        self.ask(proxy, ctx, move |site| {
            Answer::Part(span, site.part(&user, span, now, days))
        });
    }

    fn ask(
        &self,
        proxy: &crate::settings::ProxyConfig,
        ctx: &egui::Context,
        work: impl FnOnce(&Site) -> Answer + Send + 'static,
    ) {
        let (answers, turn, base) = (self.channel.0.clone(), self.turn, self.site.clone());
        let (proxy, ctx) = (proxy.clone(), ctx.clone());
        std::thread::spawn(move || {
            let site = Site {
                base,
                client: crate::http::build_blocking(&proxy, Duration::from_secs(30)),
            };
            let _ = answers.send((turn, work(&site)));
            ctx.request_repaint();
        });
    }

    /// Takes in what the reading threads have finished.
    pub fn poll(&mut self) {
        while let Ok((turn, answer)) = self.channel.1.try_recv() {
            if turn != self.turn {
                continue;
            }
            self.version += 1;
            match answer {
                Answer::Account(Ok(account)) => {
                    self.forget();
                    self.typed.clear();
                    self.saved.account = Some(account);
                    self.save();
                }
                Answer::Account(Err(error)) => {
                    self.connecting = false;
                    self.connect_error = Some(error);
                }
                Answer::Part(span, answer) => {
                    self.busy = None;
                    match answer {
                        Ok((part, days)) => {
                            let now = Instant::now();
                            self.failed.remove(&span);
                            self.parts.insert(span, (Arc::new(part), now));
                            if let Some(days) = days {
                                self.days = Some((Arc::new(days), now));
                            }
                        }
                        Err(error) => {
                            log::warn!("stats.fm: {error}");
                            self.failed.insert(span, (error, Instant::now()));
                        }
                    }
                }
            }
        }
    }

    /// The page's figures for a span, once they have been read.
    pub fn summary(&self, span: Span, today: i64) -> Option<(Summary, Always)> {
        let part = &self.parts.get(&span)?.0;
        let days = &self.days.as_ref()?.0;
        Some((summary(part, days, span, today), always_of(days, today)))
    }

    /// Made-up answers, for the demo.
    pub fn demo(name: &str, songs: Vec<Row>, artists: Vec<Row>, today: i64) -> Self {
        let days: Days = (0..1_900)
            .filter(|day| day % 11 != 4)
            .map(|day| (today - day, ((day * 37 % 23 + day % 7) * 420_000) as u64))
            .collect();
        let count = |rows: &[Row], by: u32| {
            rows.iter()
                .enumerate()
                .map(|(index, row)| Row {
                    plays: by / (index as u32 + 3),
                    minutes: by / (index as u32 + 3) * 3,
                    ..row.clone()
                })
                .collect::<Vec<_>>()
        };
        let mut hours = [0; 24];
        for (hour, plays) in hours.iter_mut().enumerate() {
            *plays = [90, 40, 10, 2, 0, 0, 5, 60, 200, 260, 240, 250][hour / 2] as u32 * 3;
        }
        let part = Part {
            plays: 48_213,
            ms: 48_213 * 191_000,
            songs: 9_120,
            artists: 2_304,
            albums: 5_011,
            hours,
            top_songs: count(&songs, 1_200),
            top_artists: count(&artists, 9_000),
            top_albums: Vec::new(),
            genres: [
                ("rap", 0.34),
                ("trap latino", 0.22),
                ("hyperpop", 0.14),
                ("indie", 0.08),
            ]
            .map(|(name, part)| (name.to_string(), part))
            .to_vec(),
            decades: vec![(2020, 0.7), (2010, 0.25), (2000, 0.05)],
            fame: artists.iter().map(|row| (row.name.clone(), 61)).collect(),
        };
        let part = Arc::new(part);
        let now = Instant::now();
        Self {
            saved: Saved {
                account: Some(Account {
                    id: name.into(),
                    name: name.into(),
                }),
                declined: false,
            },
            parts: Span::ALL
                .iter()
                .map(|(span, _)| (*span, (part.clone(), now)))
                .collect(),
            days: Some((Arc::new(days), now)),
            ..Self::default()
        }
    }
}

fn summary(part: &Part, days: &Days, span: Span, today: i64) -> Summary {
    let first = days.keys().copied().min().unwrap_or(today);
    let from = span.days().map_or(first, |count| today - count + 1);
    let within: Days = days
        .iter()
        .filter(|(day, _)| **day >= from)
        .map(|(day, ms)| (*day, *ms))
        .collect();
    let mut weekdays = [0u64; 7];
    for (day, ms) in &within {
        weekdays[weekday(*day)] += ms;
    }
    let before = span
        .days()
        .map(|count| from - count)
        .filter(|start| first <= *start)
        .map(|start| {
            let ms: u64 = days
                .iter()
                .filter(|(day, _)| (start..from).contains(*day))
                .map(|(_, ms)| ms)
                .sum();
            (ms / 60_000) as u32
        });
    Summary {
        stats_fm: true,
        plays: part.plays,
        minutes: (part.ms / 60_000) as u32,
        songs: part.songs,
        artists: part.artists,
        albums: part.albums,
        days: within.values().filter(|ms| **ms > 0).count() as u32,
        before,
        top_songs: part.top_songs.clone(),
        top_artists: part.top_artists.clone(),
        top_albums: part.top_albums.clone(),
        hours: part.hours,
        weekdays: weekdays.map(|ms| (ms / 60_000) as u32),
        bars: bars(span, today, first, days),
        best_day: within
            .iter()
            .max_by_key(|(day, ms)| (**ms, **day))
            .map(|(day, ms)| (*day, (ms / 60_000) as u32)),
        genres: part.genres.clone(),
        decades: part.decades.clone(),
        fame: part.fame.clone(),
        ..Summary::default()
    }
}

/// The user in what was typed: a name, "@name" or the profile's address.
fn user_of(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let user = match typed.split_once("stats.fm/") {
        Some((_, path)) => {
            let path = path.strip_prefix("user/").unwrap_or(path);
            path.split(['/', '?', '#']).next().unwrap_or_default()
        }
        None => typed.trim_start_matches('@'),
    };
    (!user.is_empty() && user.len() <= 100 && !user.contains(['/', '?', '#', ' ']))
        .then(|| user.to_string())
}

struct Site {
    base: String,
    client: Result<reqwest::blocking::Client, String>,
}

/// Why a question got no answer.
enum Refused {
    /// Not there, or not public.
    Closed,
    Other(String),
}

impl Site {
    fn get(&self, user: &str, path: &str, query: &[(&str, String)]) -> Result<Value, Refused> {
        let other = |text: &str| Refused::Other(text.to_string());
        let client = self
            .client
            .as_ref()
            .map_err(|error| Refused::Other(error.clone()))?;
        let mut address =
            reqwest::Url::parse(&self.base).map_err(|_| other("Dirección de stats.fm rota."))?;
        if let Ok(mut parts) = address.path_segments_mut() {
            parts
                .push("users")
                .push(user)
                .extend(path.split('/').filter(|part| !part.is_empty()));
        }
        let answer = client
            .get(address)
            .query(query)
            .send()
            .map_err(|_| other("No llego a stats.fm. Mira tu conexión."))?;
        match answer.status().as_u16() {
            200 => {}
            401 | 403 | 404 => return Err(Refused::Closed),
            429 => return Err(other("stats.fm pide que espere un poco.")),
            status => return Err(Refused::Other(format!("stats.fm ha fallado ({status})."))),
        }
        let mut answer: Value = answer
            .json()
            .map_err(|_| other("stats.fm ha contestado algo que no entiendo."))?;
        let held = if answer.get("item").is_some() {
            "item"
        } else {
            "items"
        };
        Ok(answer[held].take())
    }

    fn account(&self, user: &str) -> Result<Account, String> {
        let found = self.get(user, "", &[]).map_err(|refused| match refused {
            Refused::Closed => format!(
                "No encuentro a «{user}» en stats.fm. Copia el enlace de tu perfil desde la app y pégalo aquí."
            ),
            Refused::Other(error) => error,
        })?;
        let Some(id) = found["customId"]
            .as_str()
            .or(found["id"].as_str())
            .filter(|id| !id.is_empty())
        else {
            return Err("stats.fm ha contestado algo que no entiendo.".into());
        };
        let shut: Vec<&str> = [
            ("profile", "perfil"),
            ("streams", "escuchas"),
            ("streamStats", "estadísticas"),
            ("topTracks", "canciones"),
            ("topArtists", "artistas"),
            ("topAlbums", "álbumes"),
            ("topGenres", "géneros"),
        ]
        .into_iter()
        .filter(|(flag, _)| found["privacySettings"][*flag].as_bool() == Some(false))
        .map(|(_, name)| name)
        .collect();
        if !shut.is_empty() {
            return Err(format!(
                "En stats.fm tienes en privado: {}. Ponlo en público en sus ajustes de privacidad y vuelve a probar.",
                shut.join(", ")
            ));
        }
        Ok(Account {
            id: id.to_string(),
            name: found["displayName"].as_str().unwrap_or(id).to_string(),
        })
    }

    fn part(
        &self,
        user: &str,
        span: Span,
        now: i64,
        days: bool,
    ) -> Result<(Part, Option<Days>), String> {
        let zone = jiff::tz::TimeZone::system()
            .iana_name()
            .unwrap_or("UTC")
            .to_string();
        // stats.fm has names for some spans; the others go by date.
        let range = match span {
            Span::Month => ("range", "weeks".to_string()),
            Span::HalfYear => ("range", "months".to_string()),
            Span::All => ("range", "lifetime".to_string()),
            Span::Week | Span::Year => {
                let back = span.days().unwrap_or(7) * crate::mod_stats::DAY;
                ("after", ((now - back) * 1000).to_string())
            }
        };
        let get = |path: &str, more: &[(&str, String)]| {
            let mut query = vec![range.clone()];
            query.extend_from_slice(more);
            self.get(user, path, &query)
        };
        let limit = |count: u32| [("limit", count.to_string())];
        let zoned = [("timeZone", zone.clone())];
        std::thread::scope(|scope| {
            let stats = scope.spawn(|| get("streams/stats", &[]));
            let dates = scope.spawn(|| get("streams/stats/dates", &zoned));
            let songs = scope.spawn(|| get("top/tracks", &limit(100)));
            let artists = scope.spawn(|| get("top/artists", &limit(100)));
            let albums = scope.spawn(|| get("top/albums", &limit(100)));
            let genres = scope.spawn(|| get("top/genres", &limit(50)));
            let days = days.then(|| {
                scope.spawn(|| {
                    let query = [
                        ("range", "lifetime".to_string()),
                        ("timeZone", zone.clone()),
                    ];
                    self.get(user, "streams/stats/per-day", &query)
                })
            });
            let read =
                |thread: std::thread::ScopedJoinHandle<'_, Result<Value, Refused>>| match thread
                    .join()
                {
                    Ok(Ok(value)) => Ok(value),
                    Ok(Err(Refused::Closed)) => Err(
                        "stats.fm no me deja ver esto. Mira que tu perfil siga en público."
                            .to_string(),
                    ),
                    Ok(Err(Refused::Other(error))) => Err(error),
                    Err(_) => Err("No he podido leer stats.fm.".to_string()),
                };
            let stats = read(stats)?;
            let mut part = Part {
                plays: count(&stats["count"]),
                ms: stats["durationMs"].as_u64().unwrap_or(0),
                songs: count(&stats["cardinality"]["tracks"]),
                artists: count(&stats["cardinality"]["artists"]),
                albums: count(&stats["cardinality"]["albums"]),
                ..Part::default()
            };
            let days = days
                .map(read)
                .transpose()?
                .map(|days| read_days(&days["days"]));
            read_songs(&mut part, &read(songs)?);
            read_artists(&mut part, &read(artists)?);
            // The rest is not worth losing the page for.
            if let Ok(dates) = read(dates) {
                for (hour, plays) in part.hours.iter_mut().enumerate() {
                    *plays = count(&dates["hours"][hour.to_string()]["count"]);
                }
            }
            if let Ok(albums) = read(albums) {
                read_albums(&mut part, &albums);
            }
            if let Ok(genres) = read(genres) {
                read_genres(&mut part, &genres);
            }
            Ok((part, days))
        })
    }
}

fn count(value: &Value) -> u32 {
    value
        .as_f64()
        .map_or(0, |number| number.clamp(0.0, f64::from(u32::MAX)) as u32)
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// A day is dated at its local midnight.
fn read_days(days: &Value) -> Days {
    days.as_object()
        .into_iter()
        .flatten()
        .filter_map(|(at, held)| {
            let at: jiff::Timestamp = at.parse().ok()?;
            let ms = held["durationMs"].as_u64()?;
            // Midday, so a clock change cannot move it to another day.
            Some((crate::mod_stats::local_day(at.as_second() + 43_200), ms))
        })
        .collect()
}

/// A ranking's row: what every kind has in common.
fn ranked(item: &Value, thing: &Value, image: &Value) -> Option<Row> {
    Some(Row {
        name: text(&thing["name"])?,
        detail: thing["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|artist| artist["name"].as_str())
            .collect::<Vec<_>>()
            .join(", "),
        image: text(image).filter(|image| image.starts_with("https://")),
        target: text(&thing["externalIds"]["spotify"][0]),
        plays: count(&item["streams"]),
        minutes: count(&item["playedMs"]) / 60_000,
    })
}

fn read_songs(part: &mut Part, items: &Value) {
    part.top_songs = items
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let track = &item["track"];
            let mut row = ranked(item, track, &track["albums"][0]["image"])?;
            row.target = row.target.map(|id| format!("spotify:track:{id}"));
            Some(row)
        })
        .collect();
}

fn read_artists(part: &mut Part, items: &Value) {
    for item in items.as_array().into_iter().flatten() {
        let artist = &item["artist"];
        let Some(row) = ranked(item, artist, &artist["image"]) else {
            continue;
        };
        if let Some(fame) = artist["spotifyPopularity"]
            .as_u64()
            .filter(|fame| *fame > 0)
        {
            part.fame.push((row.name.clone(), fame as u32));
        }
        part.top_artists.push(row);
    }
}

fn read_albums(part: &mut Part, items: &Value) {
    let mut decades: std::collections::BTreeMap<u32, f32> = Default::default();
    for item in items.as_array().into_iter().flatten() {
        let album = &item["album"];
        let Some(row) = ranked(item, album, &album["image"]) else {
            continue;
        };
        let year = match &album["releaseDate"] {
            Value::String(date) => date.get(..4).and_then(|year| year.parse().ok()),
            Value::Number(at) => at
                .as_i64()
                .map(|at| crate::mod_stats::year(at.div_euclid(1_000)) as u32),
            _ => None,
        };
        if let Some(year) = year.filter(|year: &u32| (1900..2100).contains(year)) {
            *decades.entry(year / 10 * 10).or_default() += row.plays.max(1) as f32;
        }
        part.top_albums.push(row);
    }
    let whole: f32 = decades.values().sum();
    part.decades = decades
        .into_iter()
        .rev()
        .map(|(decade, sum)| (decade, sum / whole))
        .collect();
}

fn read_genres(part: &mut Part, items: &Value) {
    let rows: Vec<(String, f32)> = items
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, item)| {
            // Without the counts, which not every account has, the order.
            let weight = match item["streams"].as_f64() {
                Some(plays) if plays > 0.0 => plays as f32,
                _ => 1.0 / (index + 1) as f32,
            };
            Some((text(&item["genre"]["tag"])?, weight))
        })
        .collect();
    let whole: f32 = rows.iter().map(|(_, weight)| weight).sum();
    part.genres = rows
        .into_iter()
        .map(|(name, weight)| (name, weight / whole.max(f32::EPSILON)))
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Answers as stats.fm does, and keeps what it was asked.
    fn site(answer: fn(&str) -> (u16, String)) -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/api/v1", listener.local_addr().unwrap());
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let log = log.clone();
                std::thread::spawn(move || {
                    let mut head = Vec::new();
                    let mut byte = [0u8];
                    while !head.ends_with(b"\r\n\r\n") {
                        if stream.read(&mut byte).unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head).into_owned();
                    let path = head.split(' ').nth(1).unwrap_or_default().to_string();
                    let (status, body) = answer(&path);
                    log.lock().unwrap().push(path);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        (base, asked)
    }

    fn answer(path: &str) -> (u16, String) {
        let body = if path.contains("/streams/stats/per-day") {
            r#"{"items":{"average":{"count":9,"durationMs":1},"days":{
                "2026-11-23T12:00:00.000Z":{"count":9,"durationMs":3600000,"cumulative":{"count":9,"durationMs":1}},
                "2026-11-24T12:00:00.000Z":{"count":2,"durationMs":600000}}}}"#
        } else if path.contains("/streams/stats/dates") {
            r#"{"items":{"hours":{"8":{"count":3,"durationMs":10},"23":{"count":6,"durationMs":10}},"weekDays":{}}}"#
        } else if path.contains("/streams/stats") {
            r#"{"items":{"durationMs":4431907,"count":15,"cardinality":{"tracks":11,"artists":14,"albums":10}}}"#
        } else if path.contains("/top/tracks") {
            r#"{"items":[{"position":1,"streams":147,"playedMs":50176195,"indicator":null,"track":{"name":"Vals","durationMs":1,
                "albums":[{"id":1,"image":"https://i.scdn.co/image/ab","name":"D"}],"artists":[{"id":1,"name":"A"},{"id":2,"name":"B"}],
                "externalIds":{"spotify":["47cTxvgTIoDzalbverLNmh"]}}},{"position":2,"streams":null,"track":{"name":"Sin contar","artists":[],"albums":[],"externalIds":{}}}]}"#
        } else if path.contains("/top/artists") {
            r#"{"items":[{"position":1,"streams":55,"playedMs":15900000,"artist":{"name":"A","image":"http://x/y","spotifyPopularity":52,"externalIds":{"spotify":["art"]}}}]}"#
        } else if path.contains("/top/albums") {
            r#"{"items":[{"streams":3,"playedMs":60000,"album":{"name":"D","image":"","releaseDate":1104537600000,"artists":[{"name":"A"}],"externalIds":{"spotify":["alb"]}}},
                {"streams":1,"playedMs":60000,"album":{"name":"E","releaseDate":"1994-05-01T00:00:00.000Z","artists":[],"externalIds":{}}}]}"#
        } else if path.contains("/top/genres") {
            r#"{"items":[{"streams":3,"genre":{"tag":"pop"}},{"streams":1,"genre":{"tag":"rock"}}]}"#
        } else if path.contains("/users/cerrado") {
            r#"{"item":{"id":"1","customId":"cerrado","displayName":"C","privacySettings":{"profile":true,"streams":false,"topTracks":false}}}"#
        } else if path.contains("/users/nadie") {
            return (404, r#"{"message":"Not Found"}"#.into());
        } else {
            r#"{"item":{"id":"99","customId":"nico","displayName":"Nico","privacySettings":{"profile":true,"streams":true}}}"#
        };
        (200, body.to_string())
    }

    fn wait(fm: &mut StatsFm, done: impl Fn(&StatsFm) -> bool) {
        for _ in 0..500 {
            fm.poll();
            if done(fm) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("no answer");
    }

    #[test]
    fn a_user_is_a_name_or_the_profiles_address() {
        for typed in [
            "nico",
            " @nico ",
            "https://stats.fm/nico",
            "stats.fm/user/nico?x=1",
            "https://stats.fm/nico/top",
        ] {
            assert_eq!(user_of(typed).as_deref(), Some("nico"), "{typed}");
        }
        for typed in ["", "  ", "https://stats.fm/", "dos palabras", "a/b"] {
            assert_eq!(user_of(typed), None, "{typed}");
        }
    }

    #[test]
    fn connects_reads_a_span_once_and_leaves() {
        let (base, asked) = site(answer);
        let file =
            std::env::temp_dir().join(format!("statsfm-{:016x}.json", rand::random::<u64>()));
        let mut fm = StatsFm::load(file.clone());
        fm.site = base;
        let (proxy, ctx) = (crate::settings::ProxyConfig::Off, egui::Context::default());
        assert!(fm.is_offered());
        fm.typed = "nadie".into();
        fm.connect(None, &proxy, &ctx);
        wait(&mut fm, |fm| !fm.is_connecting());
        assert!(fm.connect_error.as_ref().unwrap().contains("nadie"));
        fm.typed = "cerrado".into();
        fm.connect(None, &proxy, &ctx);
        wait(&mut fm, |fm| !fm.is_connecting());
        assert!(
            fm.connect_error
                .as_ref()
                .unwrap()
                .contains("escuchas, canciones")
        );
        // Nothing typed: the Spotify account's name.
        fm.typed.clear();
        fm.connect(Some("mi cuenta"), &proxy, &ctx);
        wait(&mut fm, |fm| !fm.is_connecting());
        assert_eq!(fm.account().unwrap().id, "nico");
        assert!(
            asked
                .lock()
                .unwrap()
                .iter()
                .any(|path| path == "/api/v1/users/mi%20cuenta")
        );
        assert_eq!(StatsFm::load(file.clone()).account(), fm.account());

        asked.lock().unwrap().clear();
        fm.want(Span::Month, &proxy, &ctx);
        assert!(fm.is_reading(Span::Month));
        wait(&mut fm, |fm| !fm.is_reading(Span::Month));
        assert_eq!(fm.error(Span::Month), None);
        assert_eq!(asked.lock().unwrap().len(), 7);
        fm.want(Span::Month, &proxy, &ctx);
        assert!(!fm.is_reading(Span::Month), "kept for a while");
        let at: jiff::Timestamp = "2026-11-24T18:00:00Z".parse().unwrap();
        let today = crate::mod_stats::local_day(at.as_second());
        let (summary, always) = fm.summary(Span::Month, today).unwrap();
        assert!(summary.stats_fm);
        assert_eq!(
            (summary.plays, summary.minutes, summary.songs),
            (15, 73, 11)
        );
        assert_eq!((summary.hours[8], summary.hours[23]), (3, 6));
        assert_eq!(
            summary.top_songs[0].target.as_deref(),
            Some("spotify:track:47cTxvgTIoDzalbverLNmh")
        );
        assert_eq!(
            (
                summary.top_songs[0].detail.as_str(),
                summary.top_songs[0].minutes
            ),
            ("A, B", 836)
        );
        assert_eq!(
            (summary.top_songs[1].plays, &summary.top_songs[1].target),
            (0, &None)
        );
        assert_eq!(summary.top_artists[0].image, None, "only over https");
        assert_eq!(summary.top_artists[0].target.as_deref(), Some("art"));
        assert_eq!(summary.decades, [(2000, 0.75), (1990, 0.25)]);
        assert_eq!(summary.genres[0], ("pop".to_string(), 0.75));
        assert_eq!(summary.fame, [("A".to_string(), 52)]);
        assert_eq!((summary.days, summary.best_day.unwrap().1), (2, 60));
        assert_eq!(summary.before, None, "it does not reach that far back");
        assert_eq!((always.streak, always.best_streak), (2, 2));

        // The days are known already; a week goes by date.
        asked.lock().unwrap().clear();
        fm.want(Span::Week, &proxy, &ctx);
        wait(&mut fm, |fm| !fm.is_reading(Span::Week));
        let paths = asked.lock().unwrap().clone();
        assert_eq!(paths.len(), 6);
        assert!(paths.iter().all(|path| path.contains("after=")));

        fm.disconnect();
        assert!(fm.account().is_none() && !fm.is_offered());
        assert!(fm.summary(Span::Month, today).is_none());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_failure_is_told_and_not_repeated_at_once() {
        let (base, asked) = site(|_| (429, "{}".into()));
        let mut fm = StatsFm {
            site: base,
            ..StatsFm::default()
        };
        fm.saved.account = Some(Account {
            id: "nico".into(),
            name: "Nico".into(),
        });
        let (proxy, ctx) = (crate::settings::ProxyConfig::Off, egui::Context::default());
        fm.want(Span::All, &proxy, &ctx);
        wait(&mut fm, |fm| !fm.is_reading(Span::All));
        assert!(fm.error(Span::All).unwrap().contains("espere"));
        let before = asked.lock().unwrap().len();
        fm.want(Span::All, &proxy, &ctx);
        assert!(!fm.is_reading(Span::All));
        assert_eq!(asked.lock().unwrap().len(), before);
        fm.refresh();
        fm.want(Span::All, &proxy, &ctx);
        assert!(fm.is_reading(Span::All));
    }
}
