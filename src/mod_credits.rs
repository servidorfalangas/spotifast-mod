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

/// Reads Spotify's current, grouped credits (`queryTrackCreditsGroupedModal`):
/// contributors each with a role and a role group, plus the sources.
pub fn parse_grouped(json: &Value) -> Option<Credits> {
    let track = json.pointer("/data/trackUnion")?;
    let title = track["name"].as_str().unwrap_or_default().to_string();
    let mut roles: Vec<Role> = Vec::new();
    for item in track
        .pointer("/creditsTrait/contributors/items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = item["name"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let group = role_label(
            item.pointer("/roleGroup/name")
                .and_then(Value::as_str)
                .unwrap_or("Other"),
        );
        let artist_id = item["uri"]
            .as_str()
            .or_else(|| item.pointer("/reference/uri").and_then(Value::as_str))
            .and_then(|uri| uri.strip_prefix("spotify:artist:"))
            .filter(|id| !id.is_empty())
            .map(str::to_string);
        let role = item["role"]
            .as_str()
            .map(str::trim)
            .filter(|role| !role.is_empty())
            .map(subrole_label);
        let index = match roles.iter().position(|held| held.title == group) {
            Some(index) => index,
            None => {
                roles.push(Role {
                    title: group,
                    people: Vec::new(),
                });
                roles.len() - 1
            }
        };
        let people = &mut roles[index].people;
        // One person with several roles in a group is one line, as Spotify shows.
        match people.iter_mut().find(|person| person.name == name) {
            Some(person) => {
                if let Some(role) = role
                    && !person.roles.contains(&role)
                {
                    person.roles.push(role);
                }
                if person.artist_id.is_none() {
                    person.artist_id = artist_id;
                }
            }
            None => people.push(Person {
                name: name.to_string(),
                artist_id,
                roles: role.into_iter().collect(),
            }),
        }
    }
    let sources: Vec<String> = track
        .pointer("/creditsTrait/sources/items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|source| source["name"].as_str())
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
        "performers" | "artists" | "artist" => "Artista".into(),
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
        "composer" => "Compositor/a".into(),
        "lyricist" => "Letrista".into(),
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
        assert_eq!(credits.roles[0].title, "Artista");
        assert_eq!(credits.roles[0].people[0].artist_id.as_deref(), Some("xyz"));
        assert_eq!(credits.roles[0].people[0].roles, ["Artista principal"]);
        assert_eq!(credits.roles[1].people[0].artist_id, None);
        assert_eq!(credits.sources, ["Kitty Records"]);
    }

    #[test]
    fn reads_spotifys_grouped_credits() {
        let json = serde_json::json!({"data": {"trackUnion": {
            "__typename": "Track",
            "name": "NOCHES EN TÁNGER",
            "creditsTrait": {
                "contributors": {"items": [
                    {"name": "Nostos", "role": "Main Artist", "roleGroup": {"name": "Artist"}, "uri": "spotify:artist:3pll"},
                    {"name": "caos!", "role": "Main Artist", "roleGroup": {"name": "Artist"}, "reference": {"uri": "spotify:artist:1UrG"}},
                    {"name": "Caos Antipublic", "role": "Lyricist", "roleGroup": {"name": "Composition & Lyrics"}},
                    {"name": "Caos Antipublic", "role": "Composer", "roleGroup": {"name": "Composition & Lyrics"}}
                ]},
                "sources": {"items": [{"name": "Antipublic"}]}
            }
        }}});
        let credits = parse_grouped(&json).unwrap();
        assert_eq!(credits.title, "NOCHES EN TÁNGER");
        assert_eq!(credits.roles.len(), 2);
        assert_eq!(credits.roles[0].title, "Artista");
        assert_eq!(
            credits.roles[0].people[1].artist_id.as_deref(),
            Some("1UrG")
        );
        assert_eq!(credits.roles[1].title, "Composición y letra");
        assert_eq!(credits.roles[1].people.len(), 1);
        assert_eq!(
            credits.roles[1].people[0].roles,
            ["Letrista", "Compositor/a"]
        );
        assert_eq!(credits.sources, ["Antipublic"]);
    }

    #[test]
    fn an_empty_answer_is_none() {
        assert_eq!(parse(&serde_json::json!({"roleCredits": []})), None);
    }
}
