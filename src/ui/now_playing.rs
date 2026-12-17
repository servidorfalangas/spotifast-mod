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

    // The title, then the artists, each opening its page.
    wrapped(ui, &now.title, theme::bold(22.0), palette.text, 2);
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

    // Mod: Spotify's credits for the playing song.
    if now.uri.starts_with("spotify:track:")
        && theme::link(ui, "Mostrar créditos", theme::bold(14.0), palette.secondary).clicked()
    {
        app.actions.push(Action::ShowCredits {
            uri: now.uri.clone(),
            title: now.title.clone(),
        });
    }
    ui.add_space(16.0);

    // A card about the first artist, as Spotify shows under the song.
    if let Some(id) = now.artists.first().and_then(|artist| artist.id.clone()) {
        artist_card(app, ui, &id, &palette);
    }
    ui.add_space(12.0);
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
    let listeners = app.play_counts.get(&uri).copied();

    let width = ui.available_width();
    let image_height = (width * 0.66).round();
    let text_height = 96.0;
    let (card, response) =
        ui.allocate_exact_size(vec2(width, image_height + text_height), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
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
        widgets::paint_cover(
            ui,
            palette,
            pick_image(&artist.images, 640),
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
            pos2(band.left() + 14.0, band.center().y),
            egui::Align2::LEFT_CENTER,
            "Información sobre el artista",
            theme::bold(14.0),
            egui::Color32::WHITE,
        );
        let text_top = image.bottom() + 14.0;
        let left = card.left() + 14.0;
        let name_galley = crate::bidi::layout(
            ui.painter(),
            &artist.name,
            theme::bold(16.0),
            palette.text,
            width - 28.0,
            1,
            Some(crate::bidi::ELLIPSIS),
        );
        ui.painter()
            .galley(pos2(left, text_top), name_galley, palette.text);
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
    }
    if response.clicked() {
        app.actions.push(Action::Open(Page::Artist(id.to_string())));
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
