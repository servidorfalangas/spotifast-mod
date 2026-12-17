//! Mod: a first start set up as the mod's own: the Spotify theme is in the
//! themes folder, and a copy with no settings yet starts with it chosen.

use std::path::Path;

/// The Spotify-like palette the mod is made for.
const SPOTIFY_THEME: &str = include_str!("mod_spotify_theme.json");
const SPOTIFY_THEME_FILE: &str = "Spotify.json";

/// Runs before the window opens. `fresh` is true when no settings file
/// existed, so nobody has chosen a theme yet.
pub fn prepare(config: &Path, settings: &mut crate::settings::Settings, fresh: bool) {
    let themes = config.join("themes");
    let file = themes.join(SPOTIFY_THEME_FILE);
    if !file.exists() {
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

#[cfg(test)]
mod tests {
    #[test]
    fn the_theme_reads() {
        let json: serde_json::Value = serde_json::from_str(super::SPOTIFY_THEME).unwrap();
        assert_eq!(json["colors"]["accent"], "#1ED760");
    }
}
