//! Mod: the page of a Spotify user, the listener or a friend.

use std::sync::Arc;

use egui::{Sense, Vec2};

use super::widgets::{self, CardCover};
use crate::app::App;
use crate::mod_profile::{Entry, Profile, user_of};
use crate::model::{Action, Loadable, Page};
use crate::theme::{self, Icon};
use crate::util::format_count;

pub fn page(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let palette = app.palette;
    match app.profiles.get(id) {
        None | Some(Loadable::NotLoaded) if !app.local_ready => {
            ui.add_space(20.0);
            theme::subtle(
                ui,
                &palette,
                "Para ver perfiles hace falta la reproducción en este ordenador. Si está activada, aparecerá en un momento.",
            );
        }
        None | Some(Loadable::NotLoaded) => {
            app.load_profile(id);
            widgets::loading_row(ui, &palette, app.locale);
        }
        Some(Loadable::Loading) => {
            widgets::loading_row(ui, &palette, app.locale);
        }
        Some(Loadable::Failed(error)) => {
            let error = error.clone();
            widgets::error_row(ui, app, &error, Some(Page::User(id.to_string())));
        }
        Some(Loadable::Loaded(profile)) => {
            let profile = profile.clone();
            contents(app, ui, id, &profile);
        }
    }
}

fn contents(app: &mut App, ui: &mut egui::Ui, id: &str, profile: &Arc<Profile>) {
    let palette = app.palette;
    let own = app.user_id() == Some(id);
    ui.add_space(20.0);
    ui.horizontal(|ui| {
        let side = 170.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        let own_image = app
            .user
            .as_ref()
            .filter(|_| own)
            .and_then(|user| crate::api::models::pick_image(&user.images, 300));
        widgets::paint_cover(
            ui,
            &palette,
            profile.image.as_deref().or(own_image),
            rect,
            side / 2.0,
            Icon::User,
            Some(app.backend.art()),
        );
        ui.add_space(18.0);
        ui.vertical(|ui| {
            ui.add_space(26.0);
            let what = if own { "Tu perfil" } else { "Perfil" };
            theme::text(ui, what, theme::medium(13.0), palette.text);
            ui.add_space(4.0);
            theme::text(ui, &profile.name, theme::bold(46.0), palette.text);
            ui.add_space(8.0);
            let counts = [
                (
                    profile.playlist_count,
                    "playlist pública",
                    "playlists públicas",
                ),
                (profile.followers, "seguidor", "seguidores"),
                (profile.following, "seguido", "seguidos"),
            ];
            let line: Vec<String> = counts
                .into_iter()
                .filter_map(|(count, one, many)| {
                    let count = count?;
                    let word = if count == 1 { one } else { many };
                    Some(format!("{} {word}", format_count(count)))
                })
                .collect();
            theme::text(
                ui,
                line.join(" • "),
                theme::regular(14.0),
                palette.secondary,
            );
            if own {
                ui.add_space(12.0);
                if theme::soft_button(ui, &palette, None, "Tus estadísticas", false).clicked() {
                    app.actions.push(Action::Open(Page::Stats));
                }
            }
        });
    });
    ui.add_space(26.0);

    if !profile.artists.is_empty() {
        widgets::shelf(
            ui,
            &palette,
            "profile-artists",
            "Artistas recientes",
            |ui| {
                for entry in &profile.artists {
                    card(app, ui, entry);
                }
            },
        );
        ui.add_space(18.0);
    }
    theme::section_title(ui, &palette, "Playlists públicas");
    ui.add_space(6.0);
    if profile.playlists.is_empty() {
        let words = if own {
            "No tienes playlists públicas."
        } else {
            "No tiene playlists públicas."
        };
        theme::subtle(ui, &palette, words);
    }
    cards(app, ui, "playlists", &profile.playlists);
    ui.add_space(26.0);
    for (title, people) in [
        ("Siguiendo", &profile.follows),
        ("Seguidores", &profile.followed_by),
    ] {
        let Some(people) = people.as_ref().filter(|people| !people.is_empty()) else {
            continue;
        };
        theme::section_title(ui, &palette, title);
        ui.add_space(6.0);
        cards(app, ui, title, people);
        ui.add_space(26.0);
    }
}

/// A grid that only draws the cards in sight, however many there are.
/// `list` tells the page's grids apart: their cards sit at the same places.
fn cards(app: &mut App, ui: &mut egui::Ui, list: &str, entries: &[Entry]) {
    ui.push_id(list, |ui| {
        let height = widgets::card_row_height(ui);
        widgets::virtual_wrapped_cards(ui, entries.len(), height, |ui, index| {
            card(app, ui, &entries[index]);
        });
    });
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
