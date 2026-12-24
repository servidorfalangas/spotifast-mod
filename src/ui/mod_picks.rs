//! Mod: picking several songs with Ctrl and Shift in the short lists that
//! are not a table: an artist's popular songs, the search and Home.

use std::collections::BTreeSet;

use crate::api::models::PlayableItem;
use crate::app::App;
use crate::model::{Action, Page, RowPick};

pub(super) struct Picks {
    page: Page,
    /// Which of the page's lists this is, and the songs it shows.
    view: String,
    len: usize,
    rows: BTreeSet<usize>,
    pub songs: Vec<PlayableItem>,
    asked: Option<(usize, RowPick)>,
}

impl Picks {
    /// `items` are the songs shown, in order.
    pub fn of(app: &App, list: &str, items: &[PlayableItem]) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        for item in items {
            item.uri().hash(&mut hasher);
        }
        let page = app.page().clone();
        let view = format!("mod-list|{list}|{:x}", hasher.finish());
        // Home has several lists, and only one has the picked songs.
        let rows = app
            .selection
            .as_ref()
            .filter(|(owner, seen, _)| *owner == page && *seen == view)
            .and_then(|_| app.picked_rows(&page).cloned())
            .unwrap_or_default();
        let songs = rows
            .iter()
            .filter_map(|row| items.get(*row).cloned())
            .collect();
        Self {
            page,
            view,
            len: items.len(),
            rows,
            songs,
            asked: None,
        }
    }

    pub fn has(&self, row: usize) -> bool {
        self.rows.contains(&row)
    }

    pub fn note(&mut self, row: usize, pick: Option<RowPick>) {
        if let Some(pick) = pick {
            self.asked = Some((row, pick));
        }
    }

    /// After the rows: takes in the click and, with songs picked, the keys
    /// the big tables have: Ctrl+A, Ctrl+C and Escape.
    pub fn finish(self, ui: &egui::Ui, app: &mut App) {
        if let Some((row, pick)) = self.asked {
            app.pick_row(&self.page, &self.view, row, pick, self.len);
            return;
        }
        if self.rows.is_empty()
            || !ui.is_enabled()
            || app.dialog.is_some()
            || ui.ctx().text_edit_focused()
            || egui::Popup::is_any_open(ui.ctx())
        {
            return;
        }
        let (all, copy, escape) = ui.input_mut(|input| {
            let copy = input.events.contains(&egui::Event::Copy);
            input.events.retain(|event| *event != egui::Event::Copy);
            (
                input.consume_key(egui::Modifiers::COMMAND, egui::Key::A),
                copy,
                input.key_pressed(egui::Key::Escape),
            )
        });
        if all {
            app.pick_rows(&self.page, &self.view, (0..self.len).collect());
        } else if escape {
            app.clear_picked_rows();
        }
        if copy {
            app.actions.push(Action::CopySongs(self.songs));
        }
    }
}
