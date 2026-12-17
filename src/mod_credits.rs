//! Mod: a song's credits (who performs, writes and produces it, and the
//! label it comes from), read from the same Spotify endpoint its own
//! clients use for "Show credits".

use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credits {
    pub title: String,
    pub roles: Vec<Role>,
    /// Where the recording comes from: labels and distributors.
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Role {
    pub title: String,
    pub people: Vec<Person>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    /// The Spotify artist id, when the person is an artist on Spotify.
    pub artist_id: Option<String>,
    pub roles: Vec<String>,
}

/// The endpoint Spotify's clients read a track's credits from.
pub fn endpoint(track_id: &str) -> String {
    format!("/track-credits-view/v0/experimental/{track_id}/credits")
}

/// Reads Spotify's answer. `None` when it holds nobody.
pub fn parse(json: &Value) -> Option<Credits> {
    let title = json["trackTitle"].as_str().unwrap_or_default().to_string();
    let roles: Vec<Role> = json["roleCredits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|role| {
            let people: Vec<Person> = role["artists"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|artist| {
                    let name = artist["name"].as_str()?.trim();
                    if name.is_empty() {
                        return None;
                    }
                    let artist_id = artist["uri"]
                        .as_str()
                        .and_then(|uri| uri.strip_prefix("spotify:artist:"))
                        .filter(|id| !id.is_empty())
                        .map(str::to_string);
                    let roles = artist["subroles"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(subrole_label)
                        .collect();
                    Some(Person {
                        name: name.to_string(),
                        artist_id,
                        roles,
                    })
                })
                .collect();
            (!people.is_empty()).then(|| Role {
                title: role_label(role["roleTitle"].as_str().unwrap_or_default()),
                people,
            })
        })
        .collect();
    let sources: Vec<String> = json["sourceNames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    (!roles.is_empty() || !sources.is_empty()).then_some(Credits {
        title,
        roles,
        sources,
    })
}

/// Spotify's role headings, as its Spanish client names them.
fn role_label(title: &str) -> String {
    match title.trim().to_lowercase().as_str() {
        "performers" | "artists" => "Intérpretes".into(),
        "writers" | "composition & lyrics" => "Composición y letra".into(),
        "producers" | "production & engineering" => "Producción e ingeniería".into(),
        "" => "Créditos".into(),
        _ => capitalized(title.trim()),
    }
}

fn subrole_label(role: &str) -> String {
    match role.trim().to_lowercase().as_str() {
        "main artist" => "Artista principal".into(),
        "featured artist" | "featuring" => "Artista invitado".into(),
        "composer" => "Composición".into(),
        "lyricist" => "Letra".into(),
        "writer" | "songwriter" => "Compositor".into(),
        "producer" => "Producción".into(),
        "co-producer" => "Coproducción".into(),
        "mixing engineer" | "mixer" => "Mezcla".into(),
        "mastering engineer" => "Masterización".into(),
        "engineer" | "recording engineer" => "Ingeniería".into(),
        "arranger" => "Arreglos".into(),
        other => capitalized(other),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_spotifys_credits() {
        let json = serde_json::json!({
            "trackUri": "spotify:track:abc",
            "trackTitle": "Disco B",
            "roleCredits": [
                {"roleTitle": "Performers", "artists": [
                    {"uri": "spotify:artist:xyz", "name": "Masayoshi Takanaka", "subroles": ["main artist"]}
                ]},
                {"roleTitle": "Writers", "artists": [
                    {"uri": "", "name": "Masayoshi Takanaka", "subroles": ["composer"]}
                ]},
                {"roleTitle": "Producers", "artists": []}
            ],
            "sourceNames": ["Kitty Records"]
        });
        let credits = parse(&json).unwrap();
        assert_eq!(credits.title, "Disco B");
        assert_eq!(credits.roles.len(), 2);
        assert_eq!(credits.roles[0].title, "Intérpretes");
        assert_eq!(credits.roles[0].people[0].artist_id.as_deref(), Some("xyz"));
        assert_eq!(credits.roles[0].people[0].roles, ["Artista principal"]);
        assert_eq!(credits.roles[1].people[0].artist_id, None);
        assert_eq!(credits.sources, ["Kitty Records"]);
    }

    #[test]
    fn an_empty_answer_is_none() {
        assert_eq!(parse(&serde_json::json!({"roleCredits": []})), None);
    }
}
