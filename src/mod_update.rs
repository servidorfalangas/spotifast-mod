//! Mod: keeps this modded build up to date from the fork's own releases
//! (github.com/servidorfalangas/spotifast-mod), built there each day on top
//! of the newest Spotifast release.
//!
//! Each start checks once, in the background, and nothing looks for updates
//! while Spotifast is closed. A newer build is downloaded, checked against
//! the SHA-256 GitHub publishes for it, and swapped in for the running
//! executable (Windows lets a running .exe be renamed), so the next start
//! runs it. The one it replaces stays beside it: a version that keeps
//! failing to start is swapped back for it, and Settings can do the same.
//! Nothing happens in a build made without `SPOTIFAST_MOD_RELEASE`, such as
//! a local one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::backend::Waker;

/// The release this build was published as, set by the fork's workflow.
pub const RELEASE: Option<&str> = option_env!("SPOTIFAST_MOD_RELEASE");

/// Whether this copy takes its updates from here and not from Spotifast's
/// own updater, which would replace the mod.
pub const OWN: bool = cfg!(windows);

/// Starts in a row that ended before `SETTLED` for a version to be given up.
const FAILED_STARTS: u32 = 3;
/// How long a start has to last to count as a good one.
const SETTLED: Duration = Duration::from_secs(20);

/// The release a background update put in place, waiting for a restart.
static READY: OnceLock<String> = OnceLock::new();
/// Whether the version before this one is still beside it.
static KEPT: AtomicBool = AtomicBool::new(false);
static CHECKING: AtomicBool = AtomicBool::new(false);
static NEWS: Mutex<Vec<News>> = Mutex::new(Vec::new());
static WAKER: OnceLock<Waker> = OnceLock::new();

/// Something to tell the listener.
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub text: String,
    pub error: bool,
}

/// The newer release this run installed, once it is ready for a restart.
pub fn ready() -> Option<&'static str> {
    READY.get().map(String::as_str)
}

/// Whether there is a version to go back to.
pub fn can_go_back() -> bool {
    KEPT.load(Ordering::Relaxed)
}

pub fn is_checking() -> bool {
    CHECKING.load(Ordering::Relaxed)
}

pub fn take_news() -> Vec<News> {
    NEWS.lock()
        .map(|mut news| std::mem::take(&mut *news))
        .unwrap_or_default()
}

fn tell(text: impl Into<String>, error: bool) {
    if let Ok(mut news) = NEWS.lock() {
        news.push(News {
            text: text.into(),
            error,
        });
    }
    if let Some(waker) = WAKER.get() {
        waker.wake();
    }
}

/// Counts this start until it is dropped or `SETTLED` goes by. A crash does
/// neither, since it aborts the program.
pub struct Start(Option<PathBuf>);

impl Drop for Start {
    fn drop(&mut self) {
        if let Some(exe) = &self.0 {
            swap::settled(exe);
        }
    }
}

/// Called by the running copy before its window opens. `None` when this
/// version had failed to start again and again and the one before it is back
/// in its place, starting once this one closes.
pub fn start(waker: &Waker) -> Option<Start> {
    let _ = WAKER.set(waker.clone());
    let (true, Some(current), Ok(exe)) = (OWN, RELEASE, std::env::current_exe()) else {
        return Some(Start(None));
    };
    let begun = swap::begin(&exe, current);
    if begun.went_back {
        log::warn!("mod update: {current} kept failing to start; back to the one before");
        restart();
        return None;
    }
    KEPT.store(begun.kept, Ordering::Relaxed);
    if let Some(note) = begun.note {
        tell(note, false);
    }
    let settle = exe.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SETTLED);
        swap::settled(&settle);
    });
    Some(Start(Some(exe)))
}

/// Puts back the version before this one, for the next start. The one left
/// is not installed again by itself.
pub fn go_back() -> Result<()> {
    let exe = std::env::current_exe().context("finding the running executable")?;
    let current = RELEASE.context("a local build has no version before it")?;
    swap::go_back(
        &exe,
        current,
        "Has vuelto a la versión anterior de Spotifast.",
    )?;
    KEPT.store(false, Ordering::Relaxed);
    Ok(())
}

/// Start this program again, from the new executable, once this one has
/// closed: Spotifast allows only one copy at a time.
pub fn restart() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let Ok(mut exe) = std::env::current_exe() else {
            return;
        };
        // The running file was renamed aside to make room for the new one.
        if exe
            .file_name()
            .is_some_and(|name| name == swap::OLD || name == swap::PREVIOUS)
        {
            exe.set_file_name("spotifast.exe");
        }
        let exe = exe.to_string_lossy().replace('\'', "''");
        let script = format!(
            "Wait-Process -Id {} -ErrorAction SilentlyContinue; Start-Process -FilePath '{exe}'",
            std::process::id()
        );
        if let Err(error) = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
            ])
            .arg(script)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            log::warn!("mod update: unable to restart: {error}");
        }
    }
}

/// How a check came out.
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows checks"))]
enum Found {
    UpToDate,
    /// Newer, and not installed because the listener asked not to.
    Newer(String),
    Installed(String),
}

/// Looks for a newer build in the background. `asked` is a press of the
/// button, which always gets an answer and installs what it finds; a check
/// of its own keeps quiet unless there is something to say.
pub fn check(asked: bool, install: bool) {
    if let Some(tag) = ready() {
        if asked {
            tell(format!("Ya está lista {tag}. Reinicia para usarla."), false);
        }
        return;
    }
    let Some(current) = RELEASE.filter(|_| OWN) else {
        if asked {
            tell("Esta copia no se actualiza sola.", false);
        }
        return;
    };
    if CHECKING.swap(true, Ordering::Relaxed) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("mod-update".into())
        .spawn(move || {
            let found = look(current, asked, install);
            CHECKING.store(false, Ordering::Relaxed);
            match found {
                Ok(Found::Installed(tag)) => {
                    log::info!("mod update: {tag} installed, used from the next start");
                    KEPT.store(true, Ordering::Relaxed);
                    let _ = READY.set(tag);
                    tell(
                        "Actualización de Spotifast lista: reinicia para usarla",
                        false,
                    );
                }
                Ok(Found::Newer(tag)) => {
                    log::info!("mod update: {tag} is out");
                    tell(
                        "Hay una versión nueva de Spotifast. Instálala en Ajustes, con «Buscar actualizaciones».",
                        false,
                    );
                }
                Ok(Found::UpToDate) => {
                    log::info!("mod update: up to date ({current})");
                    if asked {
                        tell("Ya tienes la última versión de Spotifast.", false);
                    }
                }
                Err(error) => {
                    log::warn!("mod update failed: {error:#}");
                    if asked {
                        tell("No se ha podido buscar la actualización.", true);
                    }
                }
            }
            if let Some(waker) = WAKER.get() {
                waker.wake();
            }
        });
    if started.is_err() {
        CHECKING.store(false, Ordering::Relaxed);
    }
}

#[cfg(not(windows))]
fn look(_current: &str, _asked: bool, _install: bool) -> Result<Found> {
    Ok(Found::UpToDate)
}

#[cfg(windows)]
fn look(current: &str, asked: bool, install: bool) -> Result<Found> {
    use anyhow::ensure;
    use sha2::{Digest, Sha256};

    const LATEST: &str =
        "https://api.github.com/repos/servidorfalangas/spotifast-mod/releases/latest";
    const ASSET: &str = "spotifast.exe";

    drop_background_check();
    let exe = std::env::current_exe().context("finding the running executable")?;
    let client = crate::http::plain_blocking_builder()
        .user_agent("spotifast-mod-updater")
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .build()?;
    let release: serde_json::Value = client
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .send()?
        .error_for_status()?
        .json()?;
    let tag = release["tag_name"]
        .as_str()
        .context("the release has no tag")?;
    if tag == current || !asked && swap::is_bad(&exe, tag) {
        return Ok(Found::UpToDate);
    }
    if !asked && !install {
        return Ok(Found::Newer(tag.to_string()));
    }
    let asset = release["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|asset| asset["name"] == ASSET))
        .context("the release has no spotifast.exe")?;
    let url = asset["browser_download_url"]
        .as_str()
        .context("the asset has no download link")?;
    let bytes = client.get(url).send()?.error_for_status()?.bytes()?;
    ensure!(
        bytes.len() > 10 * 1024 * 1024,
        "the download is too small ({} bytes)",
        bytes.len()
    );
    let want = asset["digest"]
        .as_str()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .context("GitHub gave no SHA-256 for the download")?;
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    ensure!(got.eq_ignore_ascii_case(want), "SHA-256 mismatch");
    swap::install(&exe, &bytes, current, tag)?;
    Ok(Found::Installed(tag.to_string()))
}

/// The scheduled task and the sign-in shortcut that the first builds came
/// with looked for updates every six hours, Spotifast open or not. Each
/// start does it now, so both go. Neither being there is the normal case.
#[cfg(windows)]
fn drop_background_check() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const NAME: &str = "Spotifast mod - actualizar";
    let task = |args: &[&str]| {
        std::process::Command::new("schtasks.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|output| output.status.success())
    };
    if task(&["/Query", "/TN", NAME]) {
        if task(&["/Delete", "/F", "/TN", NAME]) {
            log::info!("mod update: the six-hourly check is gone");
        } else {
            log::warn!("mod update: the six-hourly check could not be removed");
        }
    }
    if let Some(roaming) = std::env::var_os("APPDATA") {
        let link = Path::new(&roaming)
            .join(r"Microsoft\Windows\Start Menu\Programs\Startup")
            .join(format!("{NAME}.lnk"));
        if link.exists() && std::fs::remove_file(&link).is_ok() {
            log::info!("mod update: the sign-in check is gone");
        }
    }
}

/// The files beside the executable: the version before it, and what is known
/// of how the last starts went.
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows updates here"))]
mod swap {
    use super::*;

    /// The version before the one in place.
    pub const PREVIOUS: &str = "spotifast.prev.exe";
    /// A version on its way out that may still be running.
    pub const OLD: &str = "spotifast.old.exe";
    const NEW: &str = "spotifast.new.exe";
    const STATE: &str = "mod-update.json";
    /// The script that updates by hand reads here which version is
    /// installed: without it, it would download this same one again.
    const VERSION: &str = "mod-version.txt";

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default)]
    struct State {
        /// The version whose starts are counted.
        release: String,
        /// Its starts in a row that did not settle.
        starts: u32,
        /// The release of the version kept beside it.
        previous: Option<String>,
        /// One that was left behind, not to be installed by itself again.
        bad: Option<String>,
        /// What to say at the next start.
        note: Option<String>,
    }

    impl State {
        fn read(exe: &Path) -> Self {
            std::fs::read(exe.with_file_name(STATE))
                .ok()
                .and_then(|text| serde_json::from_slice(&text).ok())
                .unwrap_or_default()
        }

        fn write(&self, exe: &Path) -> Result<()> {
            let file = exe.with_file_name(STATE);
            let aside = file.with_extension("tmp");
            std::fs::write(&aside, serde_json::to_vec(self)?)?;
            std::fs::rename(&aside, &file)?;
            Ok(())
        }
    }

    #[derive(Debug, Default, PartialEq)]
    pub struct Begun {
        pub went_back: bool,
        /// There is a version to go back to.
        pub kept: bool,
        pub note: Option<String>,
    }

    pub fn begin(exe: &Path, current: &str) -> Begun {
        let (old, previous) = (exe.with_file_name(OLD), exe.with_file_name(PREVIOUS));
        let mut state = State::read(exe);
        // The updater of the first builds left the version before as OLD.
        // One left there after going back is the one that was wrong.
        if state.bad.is_none() && !previous.exists() {
            let _ = std::fs::rename(&old, &previous);
        }
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::remove_file(exe.with_file_name(NEW));
        if state.release != current {
            state.release = current.to_string();
            state.starts = 0;
        }
        if state.starts >= FAILED_STARTS && previous.exists() {
            let note = "La última versión de Spotifast no arrancaba bien, así que he vuelto a la anterior.";
            match go_back(exe, current, note) {
                Ok(()) => {
                    return Begun {
                        went_back: true,
                        ..Begun::default()
                    };
                }
                Err(error) => log::warn!("mod update: unable to go back: {error:#}"),
            }
        }
        state.starts += 1;
        let note = state.note.take();
        if let Err(error) = state.write(exe) {
            log::warn!("mod update: this start is not counted: {error:#}");
        }
        Begun {
            went_back: false,
            kept: previous.exists(),
            note,
        }
    }

    /// This start went well.
    pub fn settled(exe: &Path) {
        // The file next to the executable that is in place now, even when
        // the running one was renamed.
        let mut state = State::read(exe);
        if state.starts > 0 {
            state.starts = 0;
            if let Err(error) = state.write(exe) {
                log::warn!("mod update: this start is not settled: {error:#}");
            }
        }
    }

    pub fn is_bad(exe: &Path, tag: &str) -> bool {
        State::read(exe).bad.as_deref() == Some(tag)
    }

    fn note_version(exe: &Path, tag: &str) {
        if let Err(error) = std::fs::write(exe.with_file_name(VERSION), tag) {
            log::warn!("mod update: unable to note the version: {error}");
        }
    }

    /// Puts `bytes` in the executable's place and keeps the one there.
    pub fn install(exe: &Path, bytes: &[u8], current: &str, tag: &str) -> Result<()> {
        let (new, previous) = (exe.with_file_name(NEW), exe.with_file_name(PREVIOUS));
        std::fs::write(&new, bytes).context("saving the new version")?;
        std::fs::rename(exe, &previous).context("moving the running version aside")?;
        if let Err(error) = std::fs::rename(&new, exe) {
            let _ = std::fs::rename(&previous, exe);
            return Err(error).context("putting the new version in place");
        }
        let mut state = State::read(exe);
        state.previous = Some(current.to_string());
        state.bad = None;
        if let Err(error) = state.write(exe) {
            log::warn!("mod update: the version before is not noted: {error:#}");
        }
        note_version(exe, tag);
        Ok(())
    }

    /// Puts the version kept in the executable's place.
    pub fn go_back(exe: &Path, current: &str, note: &str) -> Result<()> {
        let (old, previous) = (exe.with_file_name(OLD), exe.with_file_name(PREVIOUS));
        anyhow::ensure!(previous.exists(), "there is no version before this one");
        std::fs::rename(exe, &old).context("moving this version aside")?;
        if let Err(error) = std::fs::rename(&previous, exe) {
            let _ = std::fs::rename(&old, exe);
            return Err(error).context("putting the version before in place");
        }
        let mut state = State::read(exe);
        let back = state.previous.take();
        state.bad = Some(current.to_string());
        state.starts = 0;
        state.release = back.clone().unwrap_or_default();
        state.note = Some(note.to_string());
        if let Err(error) = state.write(exe) {
            log::warn!("mod update: going back is not noted: {error:#}");
        }
        note_version(exe, back.as_deref().unwrap_or("anterior"));
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn folder(name: &str) -> PathBuf {
            let dir = std::env::temp_dir()
                .join(format!("mod-update-{name}-{:016x}", rand::random::<u64>()));
            std::fs::create_dir_all(&dir).unwrap();
            let exe = dir.join("spotifast.exe");
            std::fs::write(&exe, "A").unwrap();
            exe
        }

        fn held(exe: &Path) -> String {
            std::fs::read_to_string(exe).unwrap()
        }

        #[test]
        fn a_version_that_never_settles_gives_way_to_the_one_before() {
            let exe = folder("fails");
            assert_eq!(
                begin(&exe, "a"),
                Begun {
                    kept: false,
                    ..Begun::default()
                }
            );
            settled(&exe);
            install(&exe, b"B", "a", "b").unwrap();
            assert_eq!(held(&exe), "B");
            assert_eq!(held(&exe.with_file_name(PREVIOUS)), "A");
            // Whatever the first run does after the swap counts for nothing.
            settled(&exe);
            for _ in 0..FAILED_STARTS {
                let begun = begin(&exe, "b");
                assert!(begun.kept && !begun.went_back);
            }
            assert!(begin(&exe, "b").went_back);
            assert_eq!(held(&exe), "A");
            // The one before says what happened, once, and skips the bad one.
            let begun = begin(&exe, "a");
            assert!(begun.note.is_some() && !begun.kept && !begun.went_back);
            assert_eq!(begin(&exe, "a").note, None);
            assert!(is_bad(&exe, "b") && !is_bad(&exe, "c"));
            assert!(!exe.with_file_name(OLD).exists());
            std::fs::remove_dir_all(exe.parent().unwrap()).unwrap();
        }

        #[test]
        fn a_version_that_settles_stays_however_often_it_starts() {
            let exe = folder("settles");
            begin(&exe, "a");
            install(&exe, b"B", "a", "b").unwrap();
            for _ in 0..10 {
                assert!(!begin(&exe, "b").went_back);
                settled(&exe);
            }
            assert_eq!(held(&exe), "B");
            // The next update keeps this one instead.
            install(&exe, b"C", "b", "c").unwrap();
            assert_eq!(held(&exe.with_file_name(PREVIOUS)), "B");
            std::fs::remove_dir_all(exe.parent().unwrap()).unwrap();
        }

        #[test]
        fn without_a_version_before_it_keeps_trying() {
            let exe = folder("alone");
            for _ in 0..10 {
                assert!(!begin(&exe, "a").went_back);
            }
            assert!(go_back(&exe, "a", "").is_err());
            assert_eq!(held(&exe), "A");
            std::fs::remove_dir_all(exe.parent().unwrap()).unwrap();
        }

        #[test]
        fn the_first_updaters_leftover_is_the_version_before() {
            let exe = folder("leftover");
            std::fs::write(exe.with_file_name(OLD), "0").unwrap();
            assert!(begin(&exe, "a").kept);
            assert_eq!(held(&exe.with_file_name(PREVIOUS)), "0");
            std::fs::remove_dir_all(exe.parent().unwrap()).unwrap();
        }
    }
}
