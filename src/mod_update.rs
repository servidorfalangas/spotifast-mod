//! Mod: keeps this modded build up to date from the fork's own releases
//! (github.com/servidorfalangas/spotifast-mod), built there each day on top
//! of the newest Spotifast release.
//!
//! Each start checks once, in the background, and nothing looks for updates
//! while Spotifast is closed. A newer build is downloaded,
//! checked against the SHA-256 GitHub publishes for it, and swapped in for
//! the running executable (Windows lets a running .exe be renamed), so the
//! next start runs it. Nothing happens in a build made without
//! `SPOTIFAST_MOD_RELEASE`, such as a local one.

/// The release this build was published as, set by the fork's workflow.
pub const RELEASE: Option<&str> = option_env!("SPOTIFAST_MOD_RELEASE");

/// The release a background update put in place, waiting for a restart.
static READY: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The newer release this run installed, once it is ready for a restart.
pub fn ready() -> Option<&'static str> {
    READY.get().map(String::as_str)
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
            .is_some_and(|name| name == "spotifast.old.exe")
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

/// Start the check in the background.
pub fn spawn() {
    #[cfg(windows)]
    if let Some(current) = RELEASE {
        let _ = std::thread::Builder::new()
            .name("mod-update".into())
            .spawn(move || {
                windows::drop_background_check();
                match windows::run(current) {
                    Ok(Some(tag)) => {
                        log::info!("mod update: {tag} installed, used from the next start");
                        let _ = READY.set(tag);
                    }
                    Ok(None) => log::info!("mod update: up to date ({current})"),
                    Err(error) => log::warn!("mod update failed: {error:#}"),
                }
            });
    }
}

#[cfg(windows)]
mod windows {
    use anyhow::{Context, Result, ensure};
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    const LATEST: &str =
        "https://api.github.com/repos/servidorfalangas/spotifast-mod/releases/latest";
    const ASSET: &str = "spotifast.exe";

    /// The scheduled task and the sign-in shortcut that the first builds
    /// came with looked for updates every six hours, Spotifast open or not.
    /// Each start does it now, so both go. Neither being there is the
    /// normal case.
    pub fn drop_background_check() {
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
            let link = std::path::Path::new(&roaming)
                .join(r"Microsoft\Windows\Start Menu\Programs\Startup")
                .join(format!("{NAME}.lnk"));
            if link.exists() && std::fs::remove_file(&link).is_ok() {
                log::info!("mod update: the sign-in check is gone");
            }
        }
    }

    pub fn run(current: &str) -> Result<Option<String>> {
        let exe = std::env::current_exe().context("finding the running executable")?;
        let dir = exe.parent().context("the executable has no folder")?;
        let old = dir.join("spotifast.old.exe");
        let new = dir.join("spotifast.new.exe");
        // Leftovers from the last update, no longer running.
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::remove_file(&new);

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
        if tag == current {
            return Ok(None);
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
        if let Some(want) = asset["digest"]
            .as_str()
            .and_then(|digest| digest.strip_prefix("sha256:"))
        {
            let got: String = Sha256::digest(&bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            ensure!(got.eq_ignore_ascii_case(want), "SHA-256 mismatch");
        }
        std::fs::write(&new, &bytes).context("saving the new version")?;
        std::fs::rename(&exe, &old).context("moving the running version aside")?;
        if let Err(error) = std::fs::rename(&new, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(error).context("putting the new version in place");
        }
        // The script that updates by hand reads here which version is
        // installed: without it, it would download this same one again.
        if let Err(error) = std::fs::write(dir.join("mod-version.txt"), tag) {
            log::warn!("mod update: unable to note the version: {error}");
        }
        Ok(Some(tag.to_string()))
    }
}
