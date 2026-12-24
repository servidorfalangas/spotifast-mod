//! Mod: Spotify's round button beside a song: a plus to like it, and a green
//! tick once it is liked or in one of the listener's playlists. The tick
//! opens the list of playlists that hold it.

use egui::{Rect, Vec2};

use super::widgets::{self, PlaylistChecks};
use crate::api::models::PlayableItem;
use crate::app::App;
use crate::i18n::gettext;
use crate::model::Action;
use crate::theme::{self, Icon, Palette};

/// Paints the filled tick over the button's own thin one.
pub(crate) fn paint_tick(ui: &egui::Ui, palette: &Palette, response: &egui::Response, size: f32) {
    if !ui.is_rect_visible(response.rect) {
        return;
    }
    let center = response.rect.center();
    let color = if response.hovered() {
        palette.accent_hover
    } else {
        palette.accent
    };
    ui.painter().circle_filled(center, size / 2.0, color);
    let check = size * 0.7;
    Icon::Check
        .image(palette.on_accent, check)
        .paint_at(ui, Rect::from_center_size(center, Vec2::splat(check)));
}

/// What a click does: likes a song without the tick, or opens the checklist
/// of one that has it. Nothing changes there until Done.
pub(crate) fn act(
    app: &mut App,
    response: &egui::Response,
    item: &PlayableItem,
    marked: bool,
    popup_id: egui::Id,
) {
    if !marked {
        if response.clicked() {
            app.actions
                .push(Action::ToggleSaved(item.uri().to_string()));
        }
        return;
    }
    let ctx = response.ctx.clone();
    let query_id = popup_id.with("query");
    let checks_id = popup_id.with("checks");
    let shown = fastframe_ui::Menu::new()
        .id(popup_id)
        .close_on_click_outside(true)
        .show(response, |menu| {
            let ui = menu.ui();
            let stored = ui.data(|data| data.get_temp::<String>(query_id));
            let fresh = stored.is_none();
            let mut query = stored.unwrap_or_default();
            let mut checks = ui
                .data(|data| data.get_temp::<PlaylistChecks>(checks_id))
                .filter(|checks| checks.uri == item.uri())
                .unwrap_or_else(|| PlaylistChecks::new(app, item));
            let before = app.actions.len();
            let field = widgets::playlist_picker(
                ui,
                app,
                std::slice::from_ref(item),
                &mut query,
                Some(&mut checks),
            );
            if fresh {
                field.request_focus();
            }
            let palette = app.palette;
            widgets::picker_separator(ui, &palette);
            let done = ui
                .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::pill_button(ui, &palette, &gettext(app.locale, "Done"), true)
                })
                .inner
                .clicked();
            if done {
                apply(app, item, &checks);
            }
            ui.data_mut(|data| {
                data.insert_temp(query_id, query);
                data.insert_temp(checks_id, checks);
            });
            if done || app.actions.len() > before {
                menu.close();
            }
        });
    if shown.is_none() {
        ctx.data_mut(|data| {
            data.remove::<String>(query_id);
            data.remove::<PlaylistChecks>(checks_id);
        });
    }
}

/// What Done changes.
pub(crate) fn apply(app: &mut App, item: &PlayableItem, checks: &PlaylistChecks) {
    if checks.liked != (app.is_saved(item.uri()) == Some(true)) {
        app.actions
            .push(Action::ToggleSaved(item.uri().to_string()));
    }
    let changes = checks.changes(app, item);
    app.actions.extend(changes);
}
