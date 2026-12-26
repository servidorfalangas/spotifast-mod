//! Mod: the Now playing panel's button and the sleep timer's, at the right of
//! the player bar. In a file of their own, so that a change to the bar in
//! Spotifast does not collide with them.

use crate::app::{App, SleepTimer};
use crate::i18n::gettext;
use crate::model::Action;
use crate::theme::{self, Icon};

use super::widgets::{menu_item, menu_item_enabled};

/// The room kept beside the transport, as the bar keeps it.
const TRANSPORT_GAP: f32 = 10.0;

/// Drawn while there is room beside the transport, which ends at
/// `transport_right`.
pub(super) fn buttons(app: &mut App, ui: &mut egui::Ui, transport_right: f32) {
    let palette = app.palette;
    let fits = |ui: &egui::Ui| {
        let button = 18.0 + theme::ICON_BUTTON_PAD;
        let left = ui.min_rect().left() - ui.spacing().item_spacing.x - button;
        left - transport_right >= TRANSPORT_GAP
    };
    // The Now playing panel, as in Spotify.
    if fits(ui) {
        let color = if app.show_now_playing_panel {
            palette.accent
        } else {
            palette.secondary
        };
        if theme::icon_button(ui, Icon::Disc, 18.0, color, palette.text, "Sonando ahora").clicked()
        {
            app.actions.push(Action::ToggleNowPlayingPanel);
        }
    }
    if fits(ui) {
        sleep_timer(app, ui);
    }
}

/// Spotifast's own sleep timer at hand, green while it runs. Otherwise it is
/// only in the menu of the song that is playing.
fn sleep_timer(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let tooltip = match &app.sleep_timer {
        Some(SleepTimer::Deadline(end)) => format!(
            "Se para en {} min",
            end.saturating_duration_since(std::time::Instant::now())
                .as_secs()
                .div_ceil(60)
        ),
        Some(SleepTimer::Track { .. }) => "Se para al acabar la canción".to_string(),
        None => gettext(locale, "Sleep timer").into_owned(),
    };
    let color = if app.sleep_timer.is_some() {
        palette.accent
    } else {
        palette.secondary
    };
    let button = theme::icon_button(ui, Icon::Moon, 18.0, color, palette.text, &tooltip);
    fastframe_ui::Menu::new().show(&button, |ui| {
        ui.ui().set_min_width(200.0);
        for minutes in [5_u64, 10, 15, 30, 45, 60] {
            let label = gettext(locale, "{minutes} min").replace("{minutes}", &minutes.to_string());
            if menu_item(ui, &palette, None, &label) {
                app.actions.push(Action::SetSleepTimer(Some(minutes * 60)));
            }
        }
        let can_end = app
            .now_playing()
            .is_some_and(|now| !now.resuming && now.duration_ms > 0);
        let end = gettext(locale, "End of track");
        if menu_item_enabled(ui, &palette, None, &end, can_end) {
            app.actions.push(Action::SleepAtTrackEnd);
        }
        if app.sleep_timer.is_some()
            && menu_item(ui, &palette, None, &gettext(locale, "Cancel timer"))
        {
            app.actions.push(Action::SetSleepTimer(None));
        }
    });
}
