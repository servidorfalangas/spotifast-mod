//! Mod: the page of a Spotify user, the listener or a friend, laid out as
//! Spotify's: photo and counts over the photo's colour, then the month's
//! favourites on one's own, the playlists and the people.

use std::sync::Arc;

use super::collection::{Hero, HeroArt, hero, hero_images};
use super::mod_picks::Picks;
use super::widgets::{self, CardCover, TrackRow};
use crate::api::models::{Image, PlayableItem, pick_image};
use crate::app::App;
use crate::mod_profile::{Entry, Profile, user_of};
use crate::model::{Action, Loadable, Page, RowContext, TopPeriod};
use crate::theme::{self, Icon};
use crate::util::format_count;

/// What Spotify writes under the lists that nobody else sees.
const PRIVATE: &str = "Solo visible para ti";

/// The person's photo, once it is known.
pub(super) fn photo(app: &App, id: &str) -> Option<String> {
    app.person(id).1.or_else(|| {
        let user = app.user.as_ref().filter(|_| app.user_id() == Some(id))?;
        pick_image(&user.images, 300).map(str::to_string)
    })
}

pub fn page(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let palette = app.palette;
    app.load_profile(id);
    let (profile, waiting) = match app.profiles.get(id) {
        Some(Loadable::Loaded(profile)) => (Some(profile.clone()), None),
        Some(Loadable::Failed(error)) => (None, Some(Err(error.clone()))),
        _ => (None, Some(Ok(()))),
    };
    header(app, ui, id, profile.as_deref());
    match (profile, waiting) {
        (Some(profile), _) => contents(app, ui, id, &profile),
        (None, Some(Err(error))) => {
            widgets::error_row(ui, app, &error, Some(Page::User(id.to_string())));
        }
        _ if !app.local_ready => {
            theme::subtle(
                ui,
                &palette,
                "Para ver perfiles hace falta la reproducción en este ordenador. Si está activada, aparecerá en un momento.",
            );
        }
        _ => {
            widgets::loading_row(ui, &palette, app.locale);
        }
    }
}

/// The photo, the name and the counts: what is known of them while the rest
/// comes.
fn header(app: &mut App, ui: &mut egui::Ui, id: &str, profile: Option<&Profile>) {
    let palette = app.palette;
    let own = app.user_id() == Some(id);
    let name = profile
        .map(|profile| profile.name.clone())
        .or_else(|| app.person(id).0)
        .unwrap_or_else(|| "Perfil".into());
    let images: Vec<Image> = photo(app, id)
        .map(|url| Image {
            url,
            width: None,
            height: None,
        })
        .into_iter()
        .collect();
    let art = HeroArt::of(app);
    hero(
        app,
        ui,
        Hero {
            images: hero_images(&images, None, false, art),
            liked: false,
            kind: "Perfil".into(),
            title: &name,
            description: None,
            byline: profile.map(counts).unwrap_or_default(),
            byline_tooltip: None,
            avatar: None,
            album_uri: None,
            round: true,
        },
    );
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        if own && theme::pill_button(ui, &palette, "Tus estadísticas", false).clicked() {
            app.actions.push(Action::Open(Page::Stats));
        }
        let more = theme::icon_button(
            ui,
            Icon::Ellipsis,
            26.0,
            palette.secondary,
            palette.text,
            "Más opciones",
        );
        fastframe_ui::Menu::new().show(&more, |ui| {
            if widgets::menu_item(ui, &palette, Some(Icon::Copy), "Copiar enlace al perfil") {
                let uri = format!("spotify:user:{}", urlencoding::encode(id));
                app.actions.push(Action::CopyLink(uri));
            }
        });
    });
    ui.add_space(20.0);
}

fn counts(profile: &Profile) -> Vec<(String, Option<Page>)> {
    [
        (
            profile.playlist_count,
            "playlist pública",
            "playlists públicas",
        ),
        (profile.followers, "seguidor", "seguidores"),
        (profile.following, "seguido", "seguidos"),
    ]
    .into_iter()
    .filter_map(|(count, one, many)| {
        let count = count.filter(|count| *count > 0)?;
        let word = if count == 1 { one } else { many };
        Some((format!("{} {word}", format_count(count)), None))
    })
    .collect()
}

fn contents(app: &mut App, ui: &mut egui::Ui, id: &str, profile: &Arc<Profile>) {
    let palette = app.palette;
    let own = app.user_id() == Some(id);
    if own {
        favourites(app, ui);
    } else {
        section(
            app,
            ui,
            id,
            "Artistas escuchados recientemente",
            "",
            &profile.artists,
        );
    }
    if profile.playlists.is_empty() {
        theme::section_title(ui, &palette, "Playlists públicas");
        let words = if own {
            "No tienes playlists públicas."
        } else {
            "No tiene playlists públicas."
        };
        theme::subtle(ui, &palette, words);
        ui.add_space(26.0);
    }
    section(app, ui, id, "Playlists públicas", "", &profile.playlists);
    for (title, people) in [
        ("Seguidores", &profile.followed_by),
        ("Siguiendo", &profile.follows),
    ] {
        section(
            app,
            ui,
            id,
            title,
            "",
            people.as_deref().unwrap_or_default(),
        );
    }
}

/// The month's artists and songs, which Spotify only shows to oneself.
fn favourites(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let month = TopPeriod::ShortTerm;
    if matches!(app.stats_artists[month.index()], Loadable::NotLoaded) {
        app.request_stats(month);
    }
    let artists: Vec<Entry> = app.stats_artists[month.index()]
        .get()
        .into_iter()
        .flatten()
        .map(|artist| Entry {
            uri: artist.uri.clone(),
            name: artist.name.clone(),
            image: pick_image(&artist.images, 300).map(str::to_string),
            followers: None,
        })
        .collect();
    let own = "own";
    section(
        app,
        ui,
        own,
        "Artistas más escuchados este mes",
        PRIVATE,
        &artists,
    );

    let songs = &app.home.top_songs_by_period[month.index()];
    let songs = songs
        .get()
        .or_else(|| app.home.top_tracks_by_period[month.index()].get());
    let items: Vec<PlayableItem> = songs
        .into_iter()
        .flatten()
        .cloned()
        .map(PlayableItem::Track)
        .collect();
    if items.is_empty() {
        return;
    }
    let uris: Vec<String> = items.iter().map(|item| item.uri().to_string()).collect();
    let context = RowContext::Uris(uris.into());
    let (few, many) = (4, 20);
    let all = title_row(
        ui,
        &palette,
        own,
        "Canciones más escuchadas este mes",
        PRIVATE,
        items.len() > few,
    );
    let shown = &items[..items.len().min(if all { many } else { few })];
    let mut picks = Picks::of(app, "profile-songs", shown);
    for (index, item) in shown.iter().enumerate() {
        let pick = widgets::track_row(
            ui,
            app,
            TrackRow {
                index,
                number: Some(index + 1),
                item,
                context: &context,
                show_cover: true,
                show_album: true,
                added_at: None,
                added_by: None,
                added_by_id: None,
                show_added_by: false,
                show_plays: false,
                compact: false,
                thin: false,
                shift: 0.0,
                picked: picks.has(index),
                picked_songs: &picks.songs,
                picked_positions: &[],
                position: None,
            },
        );
        picks.note(index, pick);
    }
    picks.finish(ui, app);
    ui.add_space(30.0);
}

/// A section's title, with Spotify's "Mostrar todo" at the right when there
/// is `more` than what fits. Whether all of it is wanted.
fn title_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    of: &str,
    title: &str,
    note: &str,
    more: bool,
) -> bool {
    let id = egui::Id::unique(("mod-profile-all", of, title));
    let mut all = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    egui::Sides::new().shrink_left().show(
        ui,
        |ui| {
            theme::text(ui, title, theme::bold(20.0), palette.text);
        },
        |ui| {
            if !more {
                return;
            }
            let label = if all { "Mostrar menos" } else { "Mostrar todo" };
            if theme::link(ui, label, theme::semibold(13.0), palette.secondary).clicked() {
                all = !all;
                ui.data_mut(|data| data.insert_temp(id, all));
            }
        },
    );
    if !note.is_empty() {
        theme::subtle(ui, palette, note);
    }
    ui.add_space(6.0);
    all && more
}

/// One row of cards, or all of them. Only the cards in sight are drawn,
/// however many there are.
fn section(app: &mut App, ui: &mut egui::Ui, of: &str, title: &str, note: &str, entries: &[Entry]) {
    if entries.is_empty() {
        return;
    }
    let palette = app.palette;
    // As many as `virtual_wrapped_cards` puts in a row.
    let gap = widgets::CARD_GAP / 2.0;
    let fit = ((ui.available_width() + gap) / (widgets::CARD_WIDTH + gap)).floor();
    let fit = (fit as usize).max(1);
    let all = title_row(ui, &palette, of, title, note, entries.len() > fit);
    let shown = if all {
        entries.len()
    } else {
        entries.len().min(fit)
    };
    // The page's grids are told apart: their cards sit at the same places.
    ui.push_id(title, |ui| {
        let height = widgets::card_row_height(ui);
        widgets::virtual_wrapped_cards(ui, shown, height, |ui, index| {
            card(app, ui, &entries[index]);
        });
    });
    ui.add_space(22.0);
}

fn card(app: &mut App, ui: &mut egui::Ui, entry: &Entry) {
    let person = user_of(&entry.uri).map(str::to_string);
    let round = person.is_some() || entry.uri.starts_with("spotify:artist:");
    let here = app.playing_context_uri().as_deref() == Some(entry.uri.as_str());
    let playing = here && app.believed_playing();
    let subtitle = match (&person, entry.followers) {
        (Some(_), _) => "Perfil".to_string(),
        (None, _) if round => "Artista".to_string(),
        (None, Some(1)) => "1 guardado".to_string(),
        (None, Some(count)) if count > 1 => format!("{} guardados", format_count(count)),
        _ => "Playlist".to_string(),
    };
    let cover = CardCover {
        circular: round,
        playable: person.is_none(),
        playing,
    };
    let card = widgets::card(
        ui,
        app,
        entry.image.as_deref(),
        &entry.name,
        &subtitle,
        cover,
    );
    if card.play {
        app.actions.push(if here {
            Action::TogglePlay
        } else {
            Action::PlayContext {
                uri: entry.uri.clone(),
                offset_uri: None,
                offset_index: None,
            }
        });
    }
    if card.clicked {
        let page = person
            .map(Page::User)
            .or_else(|| Page::from_uri(&entry.uri));
        app.actions.extend(page.map(Action::Open));
    }
}
