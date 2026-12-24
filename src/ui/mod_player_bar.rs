//! Mod: the Listening activity button, the Now playing panel's and the sleep
//! timer's, at the right of the player bar. In a file of their own, so that a
//! change to the bar in Spotifast does not collide with them.

use crate::app::App;
use crate::i18n::gettext;
use crate::model::Action;
use crate::theme::{self, Icon};

/// The room kept beside the transport, as the bar keeps it.
const TRANSPORT_GAP: f32 = 10.0;

/// Drawn while there is room beside the transport, which ends at
/// `transport_right`; whether Listening activity was clicked.
pub(super) fn buttons(app: &mut App, ui: &mut egui::Ui, transport_right: f32) -> bool {
    let palette = app.palette;
    // The Listening activity button is the first to go in a narrow window,
    // so it never crowds the transport.
    let left = ui.min_rect().left() - ui.spacing().item_spacing.x - (18.0 + theme::ICON_BUTTON_PAD);
    let friends = left - transport_right >= TRANSPORT_GAP
        && theme::icon_button(
            ui,
            Icon::Users,
            18.0,
            if app.show_friends_panel {
                palette.accent
            } else {
                palette.secondary
            },
            palette.text,
            &gettext(app.locale, "Listening activity"),
        )
        .clicked();
    // The Now playing panel, as in Spotify.
    let left = ui.min_rect().left() - ui.spacing().item_spacing.x - (18.0 + theme::ICON_BUTTON_PAD);
    if left - transport_right >= TRANSPORT_GAP
        && theme::icon_button(
            ui,
            Icon::Disc,
            18.0,
            if app.show_now_playing_panel {
                palette.accent
            } else {
                palette.secondary
            },
            palette.text,
            "Sonando ahora",
        )
        .clicked()
    {
        app.actions.push(Action::ToggleNowPlayingPanel);
    }
    // The sleep timer, green while it runs.
    let left = ui.min_rect().left() - ui.spacing().item_spacing.x - (18.0 + theme::ICON_BUTTON_PAD);
    if left - transport_right >= TRANSPORT_GAP {
        let tooltip = match &app.sleep {
            Some(crate::model::Sleep::At(at)) => format!(
                "Se para en {} min",
                at.saturating_duration_since(std::time::Instant::now())
                    .as_secs()
                    .div_ceil(60)
            ),
            Some(crate::model::Sleep::AfterSong(_)) => "Se para al acabar la canción".to_string(),
            None => "Temporizador de apagado".to_string(),
        };
        let color = if app.sleep.is_some() {
            palette.accent
        } else {
            palette.secondary
        };
        if theme::icon_button(ui, Icon::Moon, 18.0, color, palette.text, &tooltip).clicked() {
            app.actions
                .push(Action::ShowDialog(crate::model::Dialog::SleepTimer));
        }
    }
    friends
}
