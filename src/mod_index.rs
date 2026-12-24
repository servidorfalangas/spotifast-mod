//! Mod: which of the listener's own playlists hold each song, for the green
//! tick beside it. Each playlist is read once through the playback session,
//! which has no quota of its own, and again only when Spotify says that it
//! changed. What was read is kept on disk, so the next start knows it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How long a playlist that could not be read waits to be asked for again.
const RETRY: Duration = Duration::from_secs(120);

#[derive(Default, Serialize, Deserialize)]
struct Held {
    /// The version of the playlist that was read.
    snapshot: Option<String>,
    songs: HashSet<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    account: String,
    lists: HashMap<String, Held>,
}

#[derive(Default)]
pub struct Index {
    file: Option<PathBuf>,
    saved: Saved,
    /// Every song of every playlist, which is what each row asks about.
    songs: HashSet<String>,
    /// The playlist being read.
    busy: Option<String>,
    failed: HashMap<String, Instant>,
    unsaved: bool,
    /// Changes with the account, so a late answer about another is dropped.
    turn: u64,
}

impl Index {
    pub fn load(file: PathBuf) -> Self {
        let saved: Saved = std::fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        let mut index = Self {
            file: Some(file),
            saved,
            ..Self::default()
        };
        index.gather();
        index
    }

    fn gather(&mut self) {
        self.songs = self
            .saved
            .lists
            .values()
            .flat_map(|list| list.songs.iter().cloned())
            .collect();
    }

    /// Whether some playlist holds the song.
    pub fn holds(&self, uri: &str) -> bool {
        self.songs.contains(uri)
    }

    /// Whether this playlist holds the song; `None` if it was never read.
    pub fn list_holds(&self, id: &str, uri: &str) -> Option<bool> {
        Some(self.saved.lists.get(id)?.songs.contains(uri))
    }

    /// The account signed out.
    pub fn forget(&mut self) {
        self.saved = Saved::default();
        self.songs.clear();
        self.failed.clear();
        self.busy = None;
        self.turn += 1;
        // The file stays: it says whose it is, and may be wanted again.
        self.unsaved = false;
    }

    /// The next playlist to read, if one is new or changed: its ID and the
    /// turn to answer with. `lists` are the account's own, with versions.
    pub fn next<'a>(
        &mut self,
        account: &str,
        lists: impl Iterator<Item = (&'a str, Option<&'a str>)>,
    ) -> Option<(String, Option<String>, u64)> {
        if self.busy.is_some() {
            return None;
        }
        if self.saved.account != account {
            // After signing out and in again, the file may be this account's.
            let file = self.file.clone();
            let turn = self.turn + 1;
            let kept = file.clone().map(Self::load).unwrap_or_default();
            *self = if kept.saved.account == account {
                kept
            } else {
                Self::default()
            };
            self.file = file;
            self.turn = turn;
            self.saved.account = account.to_string();
        }
        let mut wanted = None;
        let mut present = 0;
        let mut own = HashSet::new();
        for (id, snapshot) in lists {
            own.insert(id);
            let held = self.saved.lists.get(id);
            present += usize::from(held.is_some());
            if wanted.is_none()
                && held.is_none_or(|held| held.snapshot.as_deref() != snapshot)
                && self.failed.get(id).is_none_or(|at| at.elapsed() >= RETRY)
            {
                wanted = Some((id.to_string(), snapshot.map(str::to_string)));
            }
        }
        // Playlists deleted since no longer count.
        if present < self.saved.lists.len() {
            self.saved.lists.retain(|id, _| own.contains(id.as_str()));
            self.gather();
            self.unsaved = true;
        }
        let (id, snapshot) = wanted?;
        self.busy = Some(id.clone());
        Some((id, snapshot, self.turn))
    }

    pub fn received(
        &mut self,
        turn: u64,
        id: String,
        snapshot: Option<String>,
        songs: Result<Vec<String>, String>,
    ) {
        if turn != self.turn {
            return;
        }
        self.busy = None;
        match songs {
            Ok(songs) => {
                self.failed.remove(&id);
                let songs = songs.into_iter().collect();
                self.saved.lists.insert(id, Held { snapshot, songs });
                self.gather();
                self.unsaved = true;
            }
            Err(error) => {
                log::info!("songs of playlist {id} not read: {error}");
                self.failed.insert(id, Instant::now());
            }
        }
    }

    /// The listener just added these songs. The playlist's version changes
    /// with it, so it is read again and this only fills the wait.
    pub fn added<'a>(&mut self, id: &str, uris: impl Iterator<Item = &'a str>) {
        if let Some(list) = self.saved.lists.get_mut(id) {
            for uri in uris {
                list.songs.insert(uri.to_string());
                self.songs.insert(uri.to_string());
            }
        }
    }

    pub fn removed(&mut self, id: &str, uris: &[String]) {
        if let Some(list) = self.saved.lists.get_mut(id) {
            for uri in uris {
                list.songs.remove(uri);
            }
            self.gather();
        }
    }

    /// The file to write, once nothing more is on its way.
    pub fn unsaved(&mut self) -> Option<(PathBuf, Vec<u8>)> {
        if self.busy.is_some() || !std::mem::take(&mut self.unsaved) {
            return None;
        }
        Some((self.file.clone()?, serde_json::to_vec(&self.saved).ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "spotify:track:a";
    const B: &str = "spotify:track:b";

    fn next(index: &mut Index, lists: &[(&str, &str)]) -> Option<String> {
        index
            .next("nico", lists.iter().map(|(id, at)| (*id, Some(*at))))
            .map(|(id, ..)| id)
    }

    #[test]
    fn reads_each_playlist_once_and_again_when_it_changes() {
        let file = std::env::temp_dir().join(format!("mod-index-{:016x}", rand::random::<u64>()));
        let mut index = Index::load(file.clone());
        let lists = [("run", "1"), ("mix", "1")];
        assert_eq!(next(&mut index, &lists).as_deref(), Some("run"));
        assert_eq!(next(&mut index, &lists), None, "one at a time");
        let turn = index.turn;
        index.received(turn, "run".into(), Some("1".into()), Ok(vec![A.into()]));
        assert!(index.holds(A) && !index.holds(B));
        assert_eq!(next(&mut index, &lists).as_deref(), Some("mix"));
        index.received(turn, "mix".into(), Some("1".into()), Err("no".into()));
        assert_eq!(next(&mut index, &lists), None, "a failure waits");
        assert_eq!(index.list_holds("mix", A), None);

        let (written, text) = index.unsaved().unwrap();
        assert!(written == file && index.unsaved().is_none());
        std::fs::write(written, text).unwrap();

        // The next start knows it without asking.
        let mut index = Index::load(file.clone());
        assert!(index.holds(A));
        assert_eq!(next(&mut index, &[("run", "1")]), None);
        assert_eq!(next(&mut index, &[("run", "2")]).as_deref(), Some("run"));
        index.received(
            index.turn,
            "run".into(),
            Some("2".into()),
            Ok(vec![B.into()]),
        );
        assert!(index.holds(B) && !index.holds(A));
        // Deleted playlists stop counting.
        assert_eq!(next(&mut index, &[]), None);
        assert!(!index.holds(B));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn edits_show_at_once_and_another_account_starts_empty() {
        let mut index = Index::default();
        assert!(next(&mut index, &[("run", "1")]).is_some());
        let turn = index.turn;
        index.received(turn, "run".into(), Some("1".into()), Ok(vec![A.into()]));
        index.added("run", [B].into_iter());
        assert!(index.holds(B));
        index.removed("run", &[A.to_string()]);
        assert!(!index.holds(A) && index.holds(B));
        index.forget();
        index.received(turn, "run".into(), None, Ok(vec![A.into()]));
        assert!(!index.holds(A), "a late answer about the last account");
    }
}
