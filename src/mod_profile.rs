//! Mod: a Spotify user's public profile, the listener's own or a friend's:
//! name, photo, public playlists, recent artists and who they follow. Read
//! through the playback session from the view that Spotify's own apps show.

use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub name: String,
    pub image: Option<String>,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    pub playlist_count: Option<u64>,
    /// Artists played lately, when the user shares them.
    pub artists: Vec<Entry>,
    pub playlists: Vec<Entry>,
    /// People and artists; `None` when Spotify did not say.
    pub follows: Option<Vec<Entry>>,
    pub followed_by: Option<Vec<Entry>>,
}

/// A playlist, an artist or a person on the profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub uri: String,
    pub name: String,
    pub image: Option<String>,
    pub followers: Option<u64>,
}

/// The id in `spotify:user:<id>`.
pub fn user_of(uri: &str) -> Option<&str> {
    uri.strip_prefix("spotify:user:")
        .and_then(|rest| rest.split(':').next())
        .filter(|id| !id.is_empty())
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn image(value: &Value) -> Option<String> {
    let reference = value.as_str()?;
    // A playlist without a cover of its own: four albums' covers in one.
    if let Some(covers) = reference.strip_prefix("spotify:mosaic:") {
        return Some(format!(
            "https://mosaic.scdn.co/300/{}",
            covers.replace(':', "")
        ));
    }
    match reference.strip_prefix("spotify:image:") {
        Some(file) => Some(format!("https://i.scdn.co/image/{file}")),
        None => reference
            .starts_with("https://")
            .then(|| reference.to_string()),
    }
}

fn entries(value: &Value) -> Vec<Entry> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let uri = text(&item["uri"])?;
            Some(Entry {
                // Some people have no name of their own, only an id.
                name: text(&item["name"]).or_else(|| user_of(&uri).map(str::to_string))?,
                image: image(&item["image_url"]),
                followers: item["followers_count"].as_u64(),
                uri,
            })
        })
        .collect()
}

pub fn parse(
    id: &str,
    profile: &Value,
    follows: Option<&Value>,
    followed_by: Option<&Value>,
) -> Profile {
    let people = |list: Option<&Value>| Some(entries(list?.get("profiles")?));
    Profile {
        name: text(&profile["name"]).unwrap_or_else(|| id.to_string()),
        image: image(&profile["image_url"]),
        followers: profile["followers_count"].as_u64(),
        following: profile["following_count"].as_u64(),
        playlist_count: profile["total_public_playlists_count"].as_u64(),
        artists: entries(&profile["recently_played_artists"]),
        playlists: entries(&profile["public_playlists"]),
        follows: people(follows),
        followed_by: people(followed_by),
    }
}

/// Reads a profile. The lists of people may be missing without losing the
/// rest of the page.
pub async fn read(session: &librespot_core::Session, id: &str) -> anyhow::Result<Profile> {
    let user = urlencoding::encode(id);
    let client = session.spclient();
    let (profile, follows, followed_by) = tokio::join!(
        client.get_user_profile(&user, Some(200), Some(10)),
        client.get_user_following(&user),
        client.get_user_followers(&user),
    );
    let profile: Value = serde_json::from_slice(&profile?)?;
    let list = |answer: librespot_core::spclient::SpClientResult| -> Option<Value> {
        serde_json::from_slice(&answer.ok()?).ok()
    };
    let (follows, followed_by) = (list(follows), list(followed_by));
    Ok(parse(id, &profile, follows.as_ref(), followed_by.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_profile_and_the_people_on_it() {
        let profile = serde_json::json!({
            "uri": "spotify:user:ana", "name": "Ana", "image_url": "https://i.scdn.co/image/a",
            "followers_count": 12, "following_count": 3, "total_public_playlists_count": 1,
            "recently_played_artists": [{"uri": "spotify:artist:x", "name": "X"}],
            "public_playlists": [
                {"uri": "spotify:playlist:p", "name": "Gym", "image_url": "spotify:mosaic:ab:cd", "followers_count": 2},
                {"name": "sin enlace"}
            ]
        });
        let people = serde_json::json!({"profiles": [{"uri": "spotify:user:1234"}]});
        let read = parse("ana", &profile, Some(&people), None);
        assert_eq!((read.name.as_str(), read.followers), ("Ana", Some(12)));
        assert_eq!(read.playlists.len(), 1, "one without a link is left out");
        assert_eq!(
            read.playlists[0].image.as_deref(),
            Some("https://mosaic.scdn.co/300/abcd")
        );
        assert_eq!(read.follows.unwrap()[0].name, "1234");
        assert_eq!(read.followed_by, None);
        // A profile that says almost nothing still has a name.
        assert_eq!(parse("ana", &Value::Null, None, None).name, "ana");
        assert_eq!(user_of("spotify:user:ana"), Some("ana"));
        assert_eq!(user_of("spotify:artist:ana"), None);
    }
}
