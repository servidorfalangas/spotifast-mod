//! Mod: listening statistics. Every song that counts as played is appended
//! to a small file of its own, one line each, so the figures reach further
//! back than the 500 plays the history keeps. It never leaves the computer.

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

/// The span the window shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    #[default]
    Month,
    HalfYear,
    /// The longest Spotify's own rankings reach.
    Year,
}

impl Span {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Month, "4 semanas"),
        (Self::HalfYear, "6 meses"),
        (Self::Year, "1 año"),
    ];

    fn since(self, now: i64) -> i64 {
        const DAY: i64 = 86_400;
        match self {
            Self::Month => now - 28 * DAY,
            Self::HalfYear => now - 182 * DAY,
            Self::Year => now - 365 * DAY,
        }
    }

    /// The same span in Spotify's own rankings.
    pub fn period(self) -> crate::model::TopPeriod {
        use crate::model::TopPeriod;
        match self {
            Self::Month => TopPeriod::ShortTerm,
            Self::HalfYear => TopPeriod::MediumTerm,
            Self::Year => TopPeriod::LongTerm,
        }
    }
}

/// One row of a ranking.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub detail: String,
    pub image: Option<String>,
    /// A song's URI, or an artist's ID.
    pub target: Option<String>,
    pub plays: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub plays: u32,
    pub minutes: u32,
    pub songs: u32,
    pub artists: u32,
    pub top_songs: Vec<Row>,
    pub top_artists: Vec<Row>,
    /// Plays per hour of the day, local time.
    pub hours: [u32; 24],
}

#[derive(Default)]
pub struct Stats {
    plays: Vec<Play>,
    file: Option<PathBuf>,
}

impl Stats {
    /// Reads the file, or starts it with the plays the history still holds.
    pub fn load(path: &Path, history: &[crate::api::models::PlayHistory]) -> Self {
        let mut stats = Self {
            plays: Vec::new(),
            file: Some(path.to_path_buf()),
        };
        if let Ok(text) = std::fs::read_to_string(path) {
            // A line cut short by a power cut is skipped, not the file.
            stats.plays = text
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect();
        } else {
            let mut old: Vec<Play> = history
                .iter()
                .filter_map(|play| {
                    let at = play.played_at.as_deref()?.parse::<jiff::Timestamp>().ok()?;
                    Some(Play::of(&play.track, at.as_second()))
                })
                .collect();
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
    }

    pub fn len(&self) -> usize {
        self.plays.len()
    }

    /// When the first play counted here was, in Unix seconds.
    pub fn first(&self) -> Option<i64> {
        self.plays.iter().map(|play| play.at).min()
    }

    /// Whether everything counted fits in the shortest span, so the longer
    /// ones cannot show anything else yet.
    pub fn all_recent(&self, now: i64) -> bool {
        self.first()
            .is_some_and(|first| first >= Span::Month.since(now))
    }

    pub fn is_empty(&self) -> bool {
        self.plays.is_empty()
    }

    pub fn summary(&self, span: Span, now: i64, hour: impl Fn(i64) -> usize) -> Summary {
        let since = span.since(now);
        let mut summary = Summary::default();
        let mut songs: HashMap<&str, (u32, i64, &Play)> = HashMap::new();
        let mut artists: HashMap<&str, (u32, i64, &Play)> = HashMap::new();
        let mut ms = 0u64;
        for play in self.plays.iter().filter(|play| play.at >= since) {
            summary.plays += 1;
            ms += u64::from(play.ms);
            summary.hours[hour(play.at).min(23)] += 1;
            for (map, key) in [
                (&mut songs, play.uri.as_str()),
                (&mut artists, play.artist.as_str()),
            ] {
                if key.is_empty() {
                    continue;
                }
                let held = map.entry(key).or_insert((0, 0, play));
                held.0 += 1;
                if play.at >= held.1 {
                    held.1 = play.at;
                    held.2 = play;
                }
            }
        }
        summary.minutes = (ms / 60_000) as u32;
        summary.songs = songs.len() as u32;
        summary.artists = artists.len() as u32;
        // Most played first; between equals, the one heard last.
        let top = |map: HashMap<&str, (u32, i64, &Play)>, artist: bool| {
            let mut rows: Vec<_> = map.into_values().collect();
            rows.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
            rows.into_iter()
                .take(10)
                .map(|(plays, _, play)| Row {
                    name: if artist { &play.artist } else { &play.song }.clone(),
                    detail: if artist {
                        String::new()
                    } else {
                        play.artist.clone()
                    },
                    image: play.image.clone(),
                    target: if artist {
                        play.artist_id.clone()
                    } else {
                        Some(play.uri.clone())
                    },
                    plays,
                })
                .collect::<Vec<_>>()
        };
        summary.top_songs = top(songs, false);
        summary.top_artists = top(artists, true);
        summary
    }
}

/// The local day a Unix time falls in, as "22 de diciembre".
pub fn local_day(at: i64) -> String {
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
    jiff::Timestamp::from_second(at)
        .map(|time| {
            let day = time.to_zoned(jiff::tz::TimeZone::system());
            format!("{} de {}", day.day(), MONTHS[day.month() as usize - 1])
        })
        .unwrap_or_default()
}

/// The local hour a Unix time falls in.
pub fn local_hour(at: i64) -> usize {
    jiff::Timestamp::from_second(at)
        .map(|time| time.to_zoned(jiff::tz::TimeZone::system()).hour() as usize)
        .unwrap_or(0)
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
            album: String::new(),
            image: None,
            ms: 180_000,
        }
    }

    #[test]
    fn ranks_songs_and_artists_within_the_span() {
        let mut stats = Stats::default();
        let now = 500 * 86_400;
        stats.record(play(1, "old", "Z"));
        stats.record(play(now - 300 * 86_400, "lastyear", "Z"));
        assert!(!stats.all_recent(now));
        stats.record(play(now - 50, "a", "X"));
        stats.record(play(now - 40, "b", "X"));
        stats.record(play(now - 30, "b", "X"));
        stats.record(play(now - 20, "c", "Y"));
        let month = stats.summary(Span::Month, now, |_| 21);
        assert_eq!((month.plays, month.minutes, month.songs), (4, 12, 3));
        assert_eq!(month.top_songs[0].name, "b");
        assert_eq!(month.top_songs[1].name, "c", "equals: the one heard last");
        assert_eq!(month.top_artists[0].plays, 3);
        assert_eq!(month.hours[21], 4);
        assert_eq!(stats.summary(Span::HalfYear, now, |_| 0).plays, 4);
        assert_eq!(stats.summary(Span::Year, now, |_| 0).plays, 5);
    }

    #[test]
    fn a_broken_line_loses_only_itself() {
        let dir =
            std::env::temp_dir().join(format!("spotifast-stats-{:016x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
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
}
