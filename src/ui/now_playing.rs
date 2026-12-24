//! Mod: the Now playing panel on the right, as in Spotify: the playing
//! song's cover large, its title and artists, and a card about the artist.

use egui::{CornerRadius, Frame, Margin, Rect, Sense, pos2, vec2};

use crate::api::models::pick_image;
use crate::app::{App, NowPlaying};
use crate::model::{Action, Loadable, Page};
use crate::theme::{self, Icon, Palette};
use crate::util;

use super::widgets;

pub fn side_panel(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let fit = super::yielding_panel(
        ui,
        "now-playing-panel",
        theme::SIDE_PANEL_MIN_WIDTH..=560.0,
        app.settings.queue_width,
        ui.available_width() - super::topbar::least_width(ui.ctx()),
    );
    let panel = egui::Panel::right("now-playing-panel")
        .resizable(true)
        .default_size(app.settings.queue_width)
        .size_range(fit.range.clone())
        .show_separator_line(false)
        .frame(super::spotify_card(
            Frame::new()
                .fill(palette.panel)
                .inner_margin(Margin::symmetric(12, 12)),
            false,
            true,
        ));
    let response = panel.show(ui, |ui| {
        // The panel sits where the Queue would, under the same controls.
        let window_controls =
            super::window_controls_reservation(ui.ctx(), true, false, ui.available_width());
        ui.add_space(window_controls.queue_top);
        let now = app.now_playing();
        let heading = now
            .as_ref()
            .map(|now| {
                if now.album_name.is_empty() {
                    now.subtitle.clone()
                } else {
                    now.album_name.clone()
                }
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Sonando ahora".to_string());
        let mut close = false;
        egui::Sides::new().shrink_left().show(
            ui,
            |ui| {
                ui.add_space(4.0);
                theme::text(ui, heading, theme::bold(16.0), palette.text);
            },
            |ui| {
                close = theme::icon_button(
                    ui,
                    Icon::X,
                    18.0,
                    palette.secondary,
                    palette.text,
                    "Cerrar",
                )
                .clicked();
            },
        );
        if close {
            app.actions.push(Action::ToggleNowPlayingPanel);
        }
        ui.add_space(12.0);
        egui::ScrollArea::vertical()
            .id_salt("now-playing-panel-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| match now {
                Some(now) => contents(app, ui, &now),
                None => widgets::empty_state(
                    ui,
                    &palette,
                    Icon::Music,
                    "No suena nada",
                    "Cuando pongas música, la verás aquí.",
                ),
            });
    });
    // It shares the Queue panel's width, so switching between them never
    // moves the page.
    let width = response.response.rect.width();
    if (width - app.settings.queue_width).abs() > 1.0
        && super::panel_width_chosen(ui, "now-playing-panel", &fit)
    {
        app.settings.queue_width = width;
        app.actions.push(Action::SettingsChanged);
    }
}

fn contents(app: &mut App, ui: &mut egui::Ui, now: &NowPlaying) {
    let palette = app.palette;
    let width = ui.available_width();

    // The cover, as large as the panel is wide.
    let (cover, cover_response) = ui.allocate_exact_size(vec2(width, width), Sense::click());
    widgets::paint_cover(
        ui,
        &palette,
        now.art_url.as_deref().or(now.art_small.as_deref()),
        cover,
        8.0,
        if now.is_episode {
            Icon::Radio
        } else {
            Icon::Music
        },
        Some(app.backend.art()),
    );
    let cover_response = cover_response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if cover_response.clicked() {
        if let Some(id) = &now.album_id {
            app.actions.push(Action::Open(Page::Album(id.clone())));
        } else if let Some(id) = &now.show_id {
            app.actions.push(Action::Open(Page::Show(id.clone())));
        }
    }
    ui.add_space(14.0);

    // The title with its heart, then the artists, each opening its page.
    if now.is_episode {
        wrapped(ui, &now.title, theme::bold(22.0), palette.text, 2);
    } else {
        ui.horizontal_top(|ui| {
            let heart = 34.0;
            let room = ui.available_width() - heart - ui.spacing().item_spacing.x;
            ui.allocate_ui(vec2(room, 0.0), |ui| {
                ui.set_width(room);
                wrapped(ui, &now.title, theme::bold(22.0), palette.text, 2);
            });
            let marked = app.has_tick(&now.uri);
            let (icon, color, hover, tooltip) = if marked {
                (
                    Icon::CircleCheck,
                    palette.accent,
                    palette.accent_hover,
                    "Añadir a playlist",
                )
            } else {
                (
                    Icon::CirclePlus,
                    palette.secondary,
                    palette.text,
                    "Añadir a Canciones que te gustan",
                )
            };
            let response = theme::icon_button(ui, icon, 20.0, color, hover, tooltip);
            if marked {
                super::mod_tick::paint_tick(ui, &palette, &response, 20.0);
            }
            if let Some(item) = app.now_playing_item() {
                let popup_id = egui::Id::unique("now-playing-panel-tick");
                super::mod_tick::act(app, &response, &item, marked, popup_id);
            }
        });
    }
    ui.add_space(2.0);
    if now.artists.is_empty() {
        wrapped(
            ui,
            &now.subtitle,
            theme::regular(14.0),
            palette.secondary,
            2,
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let count = now.artists.len();
            for (index, artist) in now.artists.iter().enumerate() {
                let response =
                    theme::link(ui, &artist.name, theme::regular(14.0), palette.secondary);
                if response.clicked()
                    && let Some(id) = &artist.id
                {
                    app.actions.push(Action::Open(Page::Artist(id.clone())));
                }
                if index + 1 < count {
                    theme::text(ui, ", ", theme::regular(14.0), palette.secondary);
                }
            }
        });
    }
    ui.add_space(22.0);

    // As in Spotify: the words, the artist, the credits, then what plays next.
    if !now.is_episode && lyrics_card(app, ui, now, &palette) {
        ui.add_space(16.0);
    }
    if let Some(id) = now.artists.first().and_then(|artist| artist.id.clone()) {
        artist_card(app, ui, &id, &palette);
        ui.add_space(16.0);
    }
    if now.uri.starts_with("spotify:track:") {
        credits_card(app, ui, now, &palette);
        ui.add_space(16.0);
    }
    next_card(app, ui, now, &palette);
    ui.add_space(12.0);
}

/// How many lines the card shows: the one being sung sits second.
const LYRICS_LINES: usize = 5;

/// The lines being sung, on the cover's own colour. Draws nothing, and
/// answers `false`, for a song without words.
fn lyrics_card(app: &mut App, ui: &mut egui::Ui, now: &NowPlaying, palette: &Palette) -> bool {
    if app.lyrics_uri.as_deref() != Some(now.uri.as_str())
        || matches!(app.lyrics, Loadable::NotLoaded)
    {
        app.request_lyrics();
    }
    let lines: Vec<(String, bool)> = {
        let Loadable::Loaded(Some(lyrics)) = &app.lyrics else {
            return false;
        };
        if lyrics.instrumental || lyrics.lines.is_empty() {
            return false;
        }
        let active = lyrics.active_line(now.position_ms);
        let first = active
            .unwrap_or(0)
            .saturating_sub(1)
            .min(lyrics.lines.len().saturating_sub(LYRICS_LINES));
        if now.playing
            && let Some(next) = lyrics
                .lines
                .iter()
                .filter_map(|line| line.at_ms)
                .find(|at| *at > now.position_ms)
        {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(u64::from(
                    next - now.position_ms,
                )));
        }
        lyrics
            .lines
            .iter()
            .enumerate()
            .skip(first)
            .take(LYRICS_LINES)
            .map(|(index, line)| (line.text.clone(), Some(index) == active || !lyrics.synced))
            .collect()
    };
    let tint = app
        .tint_for(now.art_small.as_deref().or(now.art_url.as_deref()))
        .unwrap_or(palette.accent);
    let fill = card_colour(tint);
    let response = Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::text(ui, "Letra", theme::bold(14.0), egui::Color32::WHITE);
            ui.add_space(8.0);
            for (line, sung) in &lines {
                let text = if line.trim().is_empty() { "♪" } else { line };
                let color = if *sung {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::from_white_alpha(120)
                };
                wrapped(ui, text, theme::bold(19.0), color, 2);
                ui.add_space(3.0);
            }
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Ver la letra entera");
    if response.clicked() {
        app.actions.push(Action::ToggleLyricsPanel);
    }
    true
}

/// The cover's colour, dark enough for white words to read over it.
fn card_colour(tint: egui::Color32) -> egui::Color32 {
    let light =
        0.299 * f32::from(tint.r()) + 0.587 * f32::from(tint.g()) + 0.114 * f32::from(tint.b());
    let scale = (96.0 / light.max(1.0)).min(1.0);
    let dim = |channel: u8| (f32::from(channel) * scale) as u8;
    egui::Color32::from_rgb(dim(tint.r()), dim(tint.g()), dim(tint.b()))
}

fn artist_card(app: &mut App, ui: &mut egui::Ui, id: &str, palette: &Palette) {
    let needs_load = app
        .artist_pages
        .get(id)
        .is_none_or(|page| matches!(page.artist, Loadable::NotLoaded));
    let uri = format!("spotify:artist:{id}");
    if needs_load || !app.play_counts.contains_key(&uri) {
        app.actions
            .push(Action::LoadNowPlayingArtist(id.to_string()));
    }
    if !app.artist_about.contains_key(id) {
        app.actions.push(Action::LoadArtistAbout(id.to_string()));
    }
    let about = match app.artist_about.get(id) {
        Some(Loadable::Loaded(about)) => Some(about.clone()),
        _ => None,
    };
    let artist = app
        .artist_pages
        .get(id)
        .and_then(|page| match &page.artist {
            Loadable::Loaded(artist) => Some(artist.clone()),
            _ => None,
        })
        .or_else(|| app.known_artist(id).cloned());
    let Some(artist) = artist else {
        return;
    };
    let listeners = app
        .play_counts
        .get(&uri)
        .copied()
        .or(about.as_ref().and_then(|about| about.monthly_listeners));

    let width = ui.available_width();
    let image_height = (width * 0.66).round();
    let left_pad = 14.0;
    let mut lines = Vec::new();
    if let Some(listeners) = listeners {
        lines.push(format!(
            "{} oyentes mensuales",
            util::format_count(listeners)
        ));
    }
    if let Some(followers) = &artist.followers {
        lines.push(format!(
            "{} seguidores",
            util::format_count(followers.total)
        ));
    }
    // The first lines of the biography, as Spotify's card shows them.
    let bio = about
        .as_ref()
        .map(|about| about.biography.replace("\n\n", " ").replace('\n', " "))
        .filter(|bio| !bio.is_empty())
        .map(|bio| {
            crate::bidi::layout(
                ui.painter(),
                &bio,
                theme::regular(13.0),
                palette.secondary,
                width - 2.0 * left_pad,
                3,
                Some(crate::bidi::ELLIPSIS),
            )
        });
    let bio_height = bio.as_ref().map_or(0.0, |galley| galley.size().y + 10.0);
    let text_height = 14.0 + 26.0 + 20.0 * lines.len() as f32 + bio_height + 12.0;
    let (card, response) =
        ui.allocate_exact_size(vec2(width, image_height + text_height), Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Ver información sobre el artista");
    if ui.is_rect_visible(card) {
        let radius = CornerRadius::same(8);
        ui.painter().rect_filled(
            card,
            radius,
            if response.hovered() {
                palette.surface_hover
            } else {
                palette.surface
            },
        );
        let image = Rect::from_min_size(card.min, vec2(width, image_height));
        let photo = about
            .as_ref()
            .and_then(|about| about.images.first().or(about.avatar.as_ref()))
            .map(String::as_str)
            .or_else(|| pick_image(&artist.images, 640));
        widgets::paint_cover(
            ui,
            palette,
            photo,
            image,
            8.0,
            Icon::User,
            Some(app.backend.art()),
        );
        // A darker band at the top, so the heading reads over any photo.
        let band = Rect::from_min_size(image.min, vec2(width, 44.0));
        ui.painter().rect_filled(
            band,
            CornerRadius {
                nw: 8,
                ne: 8,
                sw: 0,
                se: 0,
            },
            egui::Color32::from_black_alpha(90),
        );
        ui.painter().text(
            pos2(band.left() + left_pad, band.center().y),
            egui::Align2::LEFT_CENTER,
            "Información sobre el artista",
            theme::bold(14.0),
            egui::Color32::WHITE,
        );
        let text_top = image.bottom() + 14.0;
        let left = card.left() + left_pad;
        let name_galley = crate::bidi::layout(
            ui.painter(),
            &artist.name,
            theme::bold(16.0),
            palette.text,
            width - 2.0 * left_pad,
            1,
            Some(crate::bidi::ELLIPSIS),
        );
        ui.painter()
            .galley(pos2(left, text_top), name_galley, palette.text);
        let mut y = text_top + 26.0;
        for line in lines {
            ui.painter().text(
                pos2(left, y),
                egui::Align2::LEFT_TOP,
                line,
                theme::regular(13.0),
                palette.secondary,
            );
            y += 20.0;
        }
        if let Some(bio) = bio {
            ui.painter()
                .galley(pos2(left, y + 8.0), bio, palette.secondary);
        }
    }
    if response.clicked() {
        app.actions.push(Action::ShowArtistAbout(id.to_string()));
    }
}

/// A card with a heading, a link on the right, and its own contents.
fn card(
    ui: &mut egui::Ui,
    palette: &Palette,
    heading: &str,
    link: Option<&str>,
    contents: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut clicked = false;
    Frame::new()
        .fill(palette.surface)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().shrink_left().show(
                ui,
                |ui| {
                    theme::text(ui, heading, theme::bold(16.0), palette.text);
                },
                |ui| {
                    if let Some(link) = link {
                        clicked =
                            theme::link(ui, link, theme::bold(13.0), palette.secondary).clicked();
                    }
                },
            );
            ui.add_space(12.0);
            contents(ui);
        });
    clicked
}

fn credits_card(app: &mut App, ui: &mut egui::Ui, now: &NowPlaying, palette: &Palette) {
    if !app.credits.contains_key(&now.uri) {
        app.actions.push(Action::LoadCredits(now.uri.clone()));
    }
    let state = app.credits.get(&now.uri).cloned();
    let mut open_artist = None;
    let show_all = card(
        ui,
        palette,
        "Créditos",
        Some("Mostrar todos"),
        |ui| match state {
            Some(Loadable::Loaded(credits)) => {
                // The people, each once, in the order Spotify lists them.
                let mut people: Vec<(&crate::mod_credits::Person, String)> = Vec::new();
                for role in &credits.roles {
                    for person in &role.people {
                        let roles = if person.roles.is_empty() {
                            role.title.clone()
                        } else {
                            person.roles.join(", ")
                        };
                        match people.iter_mut().find(|(held, _)| held.name == person.name) {
                            Some((_, held_roles)) => {
                                if !held_roles.contains(&roles) {
                                    held_roles.push_str(", ");
                                    held_roles.push_str(&roles);
                                }
                            }
                            None => people.push((person, roles)),
                        }
                    }
                }
                if people.is_empty() {
                    theme::text(
                        ui,
                        "Spotify no tiene créditos para esta canción.",
                        theme::regular(13.0),
                        palette.secondary,
                    );
                }
                for (person, roles) in people.iter().take(4) {
                    let response = match &person.artist_id {
                        Some(_) => {
                            theme::link(ui, &person.name, theme::semibold(14.0), palette.text)
                        }
                        None => theme::text(
                            ui,
                            person.name.clone(),
                            theme::semibold(14.0),
                            palette.text,
                        ),
                    };
                    if response.clicked() {
                        open_artist = person.artist_id.clone();
                    }
                    theme::text(ui, roles.clone(), theme::regular(13.0), palette.secondary);
                    ui.add_space(10.0);
                }
            }
            Some(Loadable::Failed(message)) => {
                theme::text(ui, message, theme::regular(13.0), palette.secondary);
            }
            // Without a network nothing is on the way: no wheel to turn, which
            // would redraw the window without a pause.
            _ if !app.network_reachable => {
                theme::text(
                    ui,
                    "Sin conexión. Se cargarán cuando vuelva.",
                    theme::regular(13.0),
                    palette.secondary,
                );
            }
            _ => {
                ui.add(egui::Spinner::new().color(palette.secondary));
            }
        },
    );
    if let Some(id) = open_artist {
        app.actions.push(Action::Open(Page::Artist(id)));
    }
    if show_all {
        app.actions.push(Action::ShowCredits {
            uri: now.uri.clone(),
            title: now.title.clone(),
        });
    }
}

fn next_card(app: &mut App, ui: &mut egui::Ui, now: &NowPlaying, palette: &Palette) {
    // The queue on hand must start at this song, or its head is stale.
    let next = app.queue.get().and_then(|queue| {
        let current = queue
            .currently_playing
            .as_ref()
            .is_none_or(|playing| playing.uri() == now.uri);
        current.then(|| queue.queue.first().cloned()).flatten()
    });
    let Some(next) = next else {
        return;
    };
    let mut play = false;
    let open_queue = card(
        ui,
        palette,
        "Siguiente en la cola",
        Some("Abrir cola"),
        |ui| {
            let width = ui.available_width();
            let (row, response) = ui.allocate_exact_size(vec2(width, 56.0), Sense::click());
            let response = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Reproducir");
            if ui.is_rect_visible(row) {
                if response.hovered() {
                    ui.painter().rect_filled(
                        row.expand2(vec2(6.0, 0.0)),
                        CornerRadius::same(6),
                        palette.surface_hover,
                    );
                }
                let art = Rect::from_min_size(pos2(row.left(), row.top() + 4.0), vec2(48.0, 48.0));
                widgets::paint_cover(
                    ui,
                    palette,
                    next.image(96),
                    art,
                    4.0,
                    Icon::Music,
                    Some(app.backend.art()),
                );
                let left = art.right() + 12.0;
                let room = row.right() - left;
                let title = crate::bidi::layout(
                    ui.painter(),
                    next.name(),
                    theme::semibold(14.0),
                    palette.text,
                    room,
                    1,
                    Some(crate::bidi::ELLIPSIS),
                );
                let subtitle = crate::bidi::layout(
                    ui.painter(),
                    &next.subtitle(),
                    theme::regular(13.0),
                    palette.secondary,
                    room,
                    1,
                    Some(crate::bidi::ELLIPSIS),
                );
                ui.painter()
                    .galley(pos2(left, row.top() + 8.0), title, palette.text);
                ui.painter()
                    .galley(pos2(left, row.top() + 30.0), subtitle, palette.secondary);
            }
            play = response.clicked();
        },
    );
    if play {
        app.actions.push(Action::PlayFromRow {
            context: crate::model::RowContext::Queue,
            uri: next.uri().to_string(),
            index: 0,
        });
    }
    if open_queue {
        app.actions.push(Action::ToggleQueuePanel);
    }
}

/// How a link from "About the artist" is named: Spotify sends INSTAGRAM.
pub fn link_name(name: &str) -> String {
    match name.to_ascii_uppercase().as_str() {
        "INSTAGRAM" => "Instagram".into(),
        "TWITTER" => "X (Twitter)".into(),
        "FACEBOOK" => "Facebook".into(),
        "WIKIPEDIA" => "Wikipedia".into(),
        "YOUTUBE" => "YouTube".into(),
        "TIKTOK" => "TikTok".into(),
        _ => {
            let mut chars = name.chars();
            match chars.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()
                }
                None => String::new(),
            }
        }
    }
}

/// Text that wraps over at most `rows` lines and ends in an ellipsis.
fn wrapped(ui: &mut egui::Ui, text: &str, font: egui::FontId, color: egui::Color32, rows: usize) {
    let galley = crate::bidi::layout(
        ui.painter(),
        text,
        font,
        color,
        ui.available_width(),
        rows,
        Some(crate::bidi::ELLIPSIS),
    );
    ui.add(egui::Label::new(galley).selectable(false));
}
