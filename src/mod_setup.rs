//! Mod: a first start set up as the mod's own: the Spotify theme is in the
//! themes folder, and a copy with no settings yet starts with it chosen.

use std::path::Path;

/// The Spotify-like palette the mod is made for.
const SPOTIFY_THEME: &str = include_str!("mod_spotify_theme.json");
/// What `overlay` was in the first version of the theme.
const FIRST_OVERLAY: &str = "#000000B3";
const SPOTIFY_THEME_FILE: &str = "Spotify.json";

/// Runs before the window opens. `fresh` is true when no settings file
/// existed, so nobody has chosen a theme yet.
pub fn prepare(config: &Path, settings: &mut crate::settings::Settings, fresh: bool) {
    let themes = config.join("themes");
    let file = themes.join(SPOTIFY_THEME_FILE);
    if !file.exists() || is_first_version(&file) {
        if let Err(error) =
            std::fs::create_dir_all(&themes).and_then(|()| std::fs::write(&file, SPOTIFY_THEME))
        {
            log::warn!("mod: unable to add the Spotify theme: {error}");
            return;
        }
    }
    if fresh {
        settings.custom_theme = Some(SPOTIFY_THEME_FILE.to_string());
    }
}

/// The theme's first version, untouched: its menus and windows let what was
/// behind them show through the text. Any other file is the user's own.
fn is_first_version(file: &Path) -> bool {
    let read = |text: &str| serde_json::from_str::<serde_json::Value>(text).ok();
    let Some(held) = std::fs::read_to_string(file)
        .ok()
        .and_then(|text| read(&text))
    else {
        return false;
    };
    let Some(mut first) = read(SPOTIFY_THEME) else {
        return false;
    };
    first["colors"]["overlay"] = FIRST_OVERLAY.into();
    held == first
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_untouched_first_theme_is_replaced() {
        let folder =
            std::env::temp_dir().join(format!("spotifast-mod-theme-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("Spotify.json");
        let first = super::SPOTIFY_THEME.replace("#282828", super::FIRST_OVERLAY);
        std::fs::write(&file, &first).unwrap();
        assert!(super::is_first_version(&file));
        std::fs::write(&file, first.replace("#1ED760", "#FF0000")).unwrap();
        assert!(!super::is_first_version(&file));
        std::fs::write(&file, super::SPOTIFY_THEME).unwrap();
        assert!(!super::is_first_version(&file));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_theme_reads() {
        let json: serde_json::Value = serde_json::from_str(super::SPOTIFY_THEME).unwrap();
        assert_eq!(json["colors"]["accent"], "#1ED760");
    }
}
