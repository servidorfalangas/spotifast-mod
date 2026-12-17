//! Mod: what Spotify's "About the artist" window shows: the biography,
//! photos, monthly listeners, place in the world and the cities that
//! listen most, read from its `queryArtistAboutModal` answer.

use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub name: String,
    /// The biography as plain text, paragraphs split by blank lines.
    pub biography: String,
    /// Gallery photos, the largest copy of each.
    pub images: Vec<String>,
    pub avatar: Option<String>,
    pub monthly_listeners: Option<u64>,
    pub followers: Option<u64>,
    pub world_rank: Option<u64>,
    pub cities: Vec<City>,
    /// Instagram, Wikipedia and the like: (name, address).
    pub links: Vec<(String, String)>,
    pub verified: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct City {
    pub city: String,
    pub country: String,
    pub listeners: u64,
}

/// The persisted query Spotify's web player sends for the window.
pub const HASH: &str = "702e29a866e0b4b4fabdf974454512a2c32d93643b1969b7a3a0dd92084f05f6";

pub fn query(uri: &str) -> Value {
    serde_json::json!({
        "operationName": "queryArtistAboutModal",
        "variables": {"artistUri": uri},
        "extensions": {"persistedQuery": {"version": 1, "sha256Hash": HASH}}
    })
}

pub fn parse(body: &Value) -> Option<About> {
    let artist = body.pointer("/data/artistUnion")?;
    if artist["__typename"]
        .as_str()
        .is_some_and(|kind| kind != "Artist")
    {
        return None;
    }
    let profile = &artist["profile"];
    let stats = &artist["stats"];
    let images = artist
        .pointer("/visuals/gallery/items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| largest(&item["sources"]))
                .collect()
        })
        .unwrap_or_default();
    let cities = stats
        .pointer("/topCities/items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(City {
                        city: item["city"].as_str()?.to_string(),
                        country: item["country"].as_str().unwrap_or_default().to_string(),
                        listeners: count(&item["numberOfListeners"])?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let links = profile
        .pointer("/externalLinks/items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some((
                        item["name"].as_str()?.to_string(),
                        item["url"].as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(About {
        name: profile["name"].as_str().unwrap_or_default().to_string(),
        biography: plain_text(
            profile
                .pointer("/biography/text")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
        images,
        avatar: largest(
            &artist
                .pointer("/visuals/avatarImage/sources")
                .cloned()
                .unwrap_or_default(),
        ),
        monthly_listeners: count(&stats["monthlyListeners"]),
        followers: count(&stats["followers"]),
        world_rank: count(&stats["worldRank"]).filter(|rank| *rank > 0),
        cities,
        links,
        verified: artist
            .pointer("/onPlatformReputationTrait/verification/isVerified")
            .or_else(|| profile.get("verified"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// The widest of a list of `{url, width}` image sources.
fn largest(sources: &Value) -> Option<String> {
    sources
        .as_array()?
        .iter()
        .filter_map(|source| {
            let url = source["url"].as_str()?;
            Some((source["width"].as_u64().unwrap_or(0), url))
        })
        .max_by_key(|(width, _)| *width)
        .map(|(_, url)| url.to_string())
}

/// Spotify sends counts as numbers or strings of digits.
fn count(value: &Value) -> Option<u64> {
    match value {
        Value::String(text) => text.parse().ok(),
        other => other.as_u64(),
    }
}

/// The biography arrives as light HTML: links to other artists, line
/// breaks, entities. Keep the words and the paragraph breaks.
pub fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            rest = &rest[start..];
            break;
        };
        let tag = rest[start + 1..start + end].trim().to_ascii_lowercase();
        if tag.starts_with("br") || tag == "/p" || tag.starts_with("p ") || tag == "p" {
            out.push('\n');
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    let decoded = decode_entities(&out);
    // Tidy the breaks: at most one blank line between paragraphs.
    let mut text = String::new();
    let mut blank = 0;
    for line in decoded.lines().map(str::trim) {
        if line.is_empty() {
            blank += 1;
            continue;
        }
        if !text.is_empty() {
            text.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        text.push_str(line);
    }
    text
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find(';').filter(|end| *end <= 10);
        let decoded = end.and_then(|end| {
            let name = &after[..end];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ if name.starts_with("#x") || name.starts_with("#X") => {
                    u32::from_str_radix(&name[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if name.starts_with('#') => name[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            }?;
            Some((ch, end))
        });
        match decoded {
            Some((ch, end)) => {
                out.push(ch);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_about_window() {
        let body = serde_json::json!({"data": {"artistUnion": {
            "__typename": "Artist",
            "profile": {
                "name": "Nostos",
                "biography": {"text": "Nacido en <a href=\"spotify:artist:1\">Madrid</a>.<br/><br/>Rock &amp; rap &#39;nuevo&#39;", "type": "AUTOBIOGRAPHY"},
                "externalLinks": {"items": [{"name": "INSTAGRAM", "url": "https://instagram.com/x"}]}
            },
            "visuals": {
                "gallery": {"items": [{"sources": [
                    {"url": "small", "width": 300, "height": 300},
                    {"url": "big", "width": 1000, "height": 1000}
                ]}]},
                "avatarImage": {"sources": [{"url": "avatar", "width": 640, "height": 640}]}
            },
            "stats": {
                "monthlyListeners": 123456,
                "followers": "789",
                "worldRank": 0,
                "topCities": {"items": [{"city": "Madrid", "country": "ES", "numberOfListeners": 5000, "region": "M"}]}
            },
            "onPlatformReputationTrait": {"verification": {"isVerified": true}}
        }}});
        let about = parse(&body).unwrap();
        assert_eq!(about.name, "Nostos");
        assert_eq!(about.biography, "Nacido en Madrid.\n\nRock & rap 'nuevo'");
        assert_eq!(about.images, vec!["big".to_string()]);
        assert_eq!(about.avatar.as_deref(), Some("avatar"));
        assert_eq!(about.monthly_listeners, Some(123456));
        assert_eq!(about.followers, Some(789));
        assert_eq!(about.world_rank, None);
        assert_eq!(about.cities[0].city, "Madrid");
        assert_eq!(about.links[0].0, "INSTAGRAM");
        assert!(about.verified);
    }

    #[test]
    fn not_an_artist() {
        let body = serde_json::json!({"data": {"artistUnion": {"__typename": "NotFound"}}});
        assert!(parse(&body).is_none());
    }
}
