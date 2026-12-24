//! Modal dialogs: playlist details, confirmations, shortcuts.

use egui::{Align, CornerRadius, Frame, Layout, Margin};

use crate::app::App;
use crate::i18n::{Locale, gettext, ngettext};
use crate::model::{Action, Dialog};
use crate::theme;

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(dialog) = app.dialog.clone() else {
        return;
    };
    if let Dialog::CoverArt { url, shown, title } = &dialog {
        cover_art(app, ctx, url, shown.as_deref(), title);
        return;
    }
    let palette = app.palette;
    let locale = app.locale;
    // fastframe-ui's dialog: the look's surface, scrim, Escape and
    // click-outside closing, and focus kept inside.
    let mut open = true;
    let done = std::cell::Cell::new(false);
    // Mod: "About the artist" is wide, as in Spotify.
    let inner_width = if matches!(dialog, Dialog::ArtistAbout { .. }) {
        640.0_f32.min(ctx.content_rect().width() - 96.0).max(420.0)
    } else if matches!(dialog, Dialog::Shortcuts) {
        // The longest descriptions ran out of the window.
        580.0_f32.min(ctx.content_rect().width() - 96.0).max(420.0)
    } else {
        420.0
    };
    let mut builder = fastframe_ui::Dialog::new("dialog")
        .width(inner_width + 48.0)
        .padding(24.0)
        .close_button(false)
        .centered()
        .entrance(fastframe_ui::DialogEntrance::Fade);
    if matches!(dialog, Dialog::Shortcuts) {
        // The shortcuts list is longer than a short window is tall. Done
        // sits in the dialog's footer, which stays in view while the list
        // scrolls above it.
        builder = builder.footer(|ui| {
            buttons(ui, |ui| {
                if theme::pill_button(ui, &palette, &gettext(locale, "Done"), true).clicked() {
                    done.set(true);
                }
            });
        });
    }
    let response = builder.show(ctx, &mut open, |ui| {
            ui.set_width(inner_width);
            match dialog {
                // Drawn by cover_art above.
                Dialog::CoverArt { .. } => {}
                Dialog::PersonalAppIntro => {
                    theme::text(ui, gettext(locale, "Register Spotifast with Spotify"), theme::bold(20.0), palette.text);
                    ui.add_space(12.0);
                    ui.add(egui::Label::new(egui::RichText::new(gettext(locale, "You're on the shared sign-in Spotifast used before. Spotifast no longer offers it, and Spotify can stop accepting it at any time. Register Spotifast so nothing stops your music. It takes about two minutes.")).font(theme::regular(14.0)).color(palette.secondary)).wrap());
                    ui.add_space(10.0);
                    ui.add_space(8.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Register Spotifast"), true).clicked() {
                            app.actions.push(Action::OpenPersonalAppSetup);
                        }
                        if theme::pill_button(ui, &palette, &gettext(locale, "Not now"), false).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
                Dialog::CreatePlaylist { .. } => create_playlist(app, ui),
                Dialog::EditPlaylist { .. } => edit_playlist(app, ui),
                Dialog::ConfirmDeletePlaylist { id, name, owned } => {
                    theme::text(
                        ui,
                        if owned {
                            gettext(locale, "Delete playlist?")
                        } else {
                            gettext(locale, "Remove from Your Library?")
                        },
                        theme::bold(20.0),
                        palette.text,
                    );
                    ui.add_space(8.0);
                    let body = if owned {
                        // Translators: {name} is a playlist name.
                        gettext(locale, "Delete “{name}”? You can recover it from Spotify for 90 days.")
                    } else {
                        // Translators: {name} is a playlist name.
                        gettext(locale, "“{name}” will no longer appear in Your Library.")
                    }
                    .replace("{name}", &name);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(body)
                                .font(theme::regular(14.0))
                                .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(20.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(
                            ui,
                            &palette,
                            &if owned {
                                gettext(locale, "Delete")
                            } else {
                                gettext(locale, "Remove")
                            },
                            true,
                        )
                        .clicked()
                        {
                            app.actions.push(Action::DeletePlaylist(id.clone()));
                        }
                        if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
                Dialog::ConfirmPlaylistDuplicates {
                    playlist_id,
                    playlist_name,
                    items,
                    position,
                    duplicate_uris,
                } => {
                    let multiple = items.len() > 1;
                    theme::text(
                        ui,
                        if multiple {
                            gettext(locale, "Songs already in this playlist")
                        } else {
                            gettext(locale, "Song already in this playlist")
                        },
                        theme::bold(20.0),
                        palette.text,
                    );
                    ui.add_space(8.0);
                    // Mod: with some new and some not, the new ones can go
                    // in alone.
                    let new = not_held(&items, &duplicate_uris);
                    let some_new = !new.is_empty();
                    let body = if some_new {
                        some_held_message(&playlist_name, items.len(), new.len())
                    } else {
                        duplicate_message(locale, &playlist_name, &items, &duplicate_uris)
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(body)
                                .font(theme::regular(14.0))
                                .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(20.0);
                    buttons(ui, |ui| {
                        if some_new
                            && theme::pill_button(ui, &palette, "Añadir solo las nuevas", true).clicked()
                        {
                            app.actions.push(Action::ConfirmAddToPlaylist {
                                playlist_id: playlist_id.clone(),
                                playlist_name: playlist_name.clone(),
                                items: new.clone(),
                                position,
                            });
                        }
                        let all = if some_new {
                            "Añadir todas".into()
                        } else {
                            gettext(locale, "Add anyway")
                        };
                        if theme::pill_button(ui, &palette, &all, !some_new).clicked() {
                            app.actions.push(Action::ConfirmAddToPlaylist {
                                playlist_id: playlist_id.clone(),
                                playlist_name: playlist_name.clone(),
                                items: items.clone(),
                                position,
                            });
                        }
                        if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
                Dialog::Credits { uri, title } => credits(app, ui, &uri, &title),
                Dialog::ArtistAbout { id } => artist_about(app, ui, &id),
                Dialog::SleepTimer => super::mod_stats::sleep_dialog(app, ui),
                Dialog::Shortcuts => {
                    theme::text(ui, gettext(locale, "Keyboard shortcuts"), theme::bold(20.0), palette.text);
                    ui.add_space(12.0);
                    // `theme::text` truncates, which in a grid makes each cell
                    // claim almost no width and turns "Ctrl+Shift+A" into
                    // "Ctrl…". A shortcut is unusable when abbreviated, so
                    // these cells are sized to their content.
                    let cell = |ui: &mut egui::Ui, text: &str, font: egui::FontId, color| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(text).font(font).color(color))
                                .extend()
                                .selectable(false),
                        );
                    };
                    // The list scrolls in the room the dialog's body has
                    // left, above the footer that holds Done.
                    let room = ui.clip_rect().bottom() - ui.cursor().top() - 1.0;
                    crate::autoscroll::show(
                        ui,
                        // egui's own salt for a scroll area that names none.
                        "scroll_area",
                        egui::ScrollArea::vertical()
                        .max_height(room.max(120.0))
                        .auto_shrink([false, true]),
                        egui::Vec2b::new(false, true),
                        |ui| {
                            egui::Grid::new("shortcuts")
                                .num_columns(2)
                                .spacing([24.0, 8.0])
                                .show(ui, |ui| {
                                    for (keys, description) in super::keys::shortcuts(locale) {
                                        cell(ui, &keys, theme::semibold(13.0), palette.text);
                                        cell(
                                            ui,
                                            &description,
                                            theme::regular(13.5),
                                            palette.secondary,
                                        );
                                        ui.end_row();
                                    }
                                });
                        },
                    );
                }
                Dialog::PremiumNeeded => {
                    theme::text(
                        ui,
                        gettext(locale, "This account cannot play music here"),
                        theme::bold(20.0),
                        palette.text,
                    );
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(gettext(
                                locale,
                                "Playback needs Spotify Premium. Free accounts can browse and search, but cannot play music through Spotifast.",
                            ))
                            .font(theme::regular(14.0))
                            .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(20.0);
                    buttons(ui, |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "OK"), true).clicked() {
                            app.actions.push(Action::CloseDialog);
                        }
                    });
                }
            }
        });
    if let Some(surface) = &response.response {
        app.dialog_rect = Some(surface.rect);
    }
    if response.closed || !open || done.get() {
        app.actions.push(Action::CloseDialog);
    }
}

// Keep button rows content-sized when the shared modal area last held a taller dialog.
fn buttons(ui: &mut egui::Ui, add_buttons: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        Layout::right_to_left(Align::Center),
        add_buttons,
    );
}

/// Mod: the songs the playlist does not hold yet, each once.
fn not_held(
    items: &[crate::api::models::PlayableItem],
    duplicate_uris: &[String],
) -> Vec<crate::api::models::PlayableItem> {
    let mut seen: std::collections::HashSet<&str> =
        duplicate_uris.iter().map(String::as_str).collect();
    items
        .iter()
        .filter(|item| seen.insert(item.uri()))
        .cloned()
        .collect()
}

fn some_held_message(playlist_name: &str, all: usize, new: usize) -> String {
    let held = all - new;
    let are = if held == 1 { "ya está" } else { "ya están" };
    let rest = if new == 1 {
        "Falta 1.".to_string()
    } else {
        format!("Faltan {new}.")
    };
    format!("{held} de las {all} canciones {are} en “{playlist_name}”. {rest}")
}

fn duplicate_message(
    locale: Locale,
    playlist_name: &str,
    items: &[crate::api::models::PlayableItem],
    duplicate_uris: &[String],
) -> String {
    let mut seen = std::collections::HashSet::new();
    let names: Vec<&str> = items
        .iter()
        .filter(|item| duplicate_uris.iter().any(|uri| uri == item.uri()))
        .map(crate::api::models::PlayableItem::name)
        .filter(|name| seen.insert(*name))
        .collect();
    let one_item = items.len() == 1;
    let message = match names.as_slice() {
        [] if one_item => {
            // Translators: {playlist} is a playlist name.
            gettext(
                locale,
                "This song is already in “{playlist}”. Add it again?",
            )
        }
        [] => {
            // Translators: {playlist} is a playlist name.
            gettext(
                locale,
                "This song is already in “{playlist}”. Add them anyway?",
            )
        }
        [name] if one_item => {
            // Translators: {name} is a song name and {playlist} a playlist name.
            gettext(locale, "“{name}” is already in “{playlist}”. Add it again?")
                .replace("{name}", name)
                .into()
        }
        [name] => {
            // Translators: {name} is a song name and {playlist} a playlist name.
            gettext(
                locale,
                "“{name}” is already in “{playlist}”. Add them anyway?",
            )
            .replace("{name}", name)
            .into()
        }
        [first, second] => {
            // Translators: {first} and {second} are song names, {playlist} a playlist name.
            gettext(
                locale,
                "“{first}” and “{second}” are already in “{playlist}”. Add them anyway?",
            )
            .replace("{first}", first)
            .replace("{second}", second)
            .into()
        }
        [first, second, rest @ ..] => ngettext(
            locale,
            // Translators: {first} and {second} are song names, {count} is how many more songs are already in the playlist, and {playlist} is a playlist name.
            "“{first}”, “{second}”, and {count} more are already in “{playlist}”. Add them anyway?",
            "“{first}”, “{second}”, and {count} more are already in “{playlist}”. Add them anyway?",
            rest.len() as u32,
        )
        .replace("{first}", first)
        .replace("{second}", second)
        .replace("{count}", &rest.len().to_string())
        .into(),
    };
    message.replace("{playlist}", playlist_name)
}

fn text_field(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    locale: crate::i18n::Locale,
    id: &str,
    text: &mut String,
    hint: &str,
    focus: bool,
) -> egui::Response {
    let response = Frame::new()
        .fill(palette.surface)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            super::widgets::text_edit(
                ui,
                locale,
                egui::TextEdit::singleline(text)
                    .id(egui::Id::unique(id))
                    .hint_text(egui::RichText::new(hint).color(palette.dim))
                    .font(theme::regular(14.0))
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    if focus && ui.memory(|memory| memory.focused().is_none()) {
        response.request_focus();
    }
    response
}

fn create_playlist(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let busy = app.playlist_busy;
    let Some(Dialog::CreatePlaylist {
        name,
        public,
        add_uris,
    }) = &mut app.dialog
    else {
        return;
    };
    theme::text(
        ui,
        gettext(locale, "New playlist"),
        theme::bold(20.0),
        palette.text,
    );
    ui.add_space(12.0);
    theme::text(
        ui,
        gettext(locale, "Name"),
        theme::medium(13.0),
        palette.secondary,
    );
    let field = text_field(
        ui,
        &palette,
        locale,
        "playlist-name",
        name,
        &gettext(locale, "My playlist"),
        true,
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        super::widgets::switch(ui, &palette, &gettext(locale, "Public playlist"), public);
        theme::text(
            ui,
            gettext(locale, "Public playlist"),
            theme::regular(14.0),
            palette.text,
        );
    });
    if !add_uris.is_empty() {
        ui.add_space(6.0);
        let count = add_uris.len();
        theme::text(
            ui,
            ngettext(
                locale,
                // Translators: {count} is the number of songs.
                "{count} song will be added.",
                "{count} songs will be added.",
                count as u32,
            )
            .replace("{count}", &count.to_string()),
            theme::regular(13.0),
            palette.secondary,
        );
    }
    ui.add_space(20.0);
    let submit = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let name_value = name.trim().to_string();
    let public_value = *public;
    let uris = add_uris.clone();
    buttons(ui, |ui| {
        if busy {
            theme::spinner(ui, 18.0, palette.accent);
        } else {
            let create = theme::pill_button(ui, &palette, &gettext(locale, "Create"), true)
                .clicked()
                || submit;
            if create && !name_value.is_empty() {
                app.actions.push(Action::CreatePlaylist {
                    name: name_value.clone(),
                    public: public_value,
                    add_uris: uris.clone(),
                });
            }
            if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                app.actions.push(Action::CloseDialog);
            }
        }
    });
}

fn edit_playlist(app: &mut App, ui: &mut egui::Ui) {
    let existing_image = if let Some(Dialog::EditPlaylist { id, .. }) = &app.dialog {
        app.library
            .playlists
            .get()
            .and_then(|playlists| playlists.iter().find(|playlist| &playlist.id == id))
            .and_then(|playlist| crate::api::models::pick_image(&playlist.images, 100))
            .map(str::to_owned)
    } else {
        None
    };
    let palette = app.palette;
    let locale = app.locale;
    let busy = app.playlist_busy;
    let Some(Dialog::EditPlaylist {
        cover,
        id,
        name,
        description,
        public,
    }) = &mut app.dialog
    else {
        return;
    };
    theme::text(
        ui,
        gettext(locale, "Edit details"),
        theme::bold(20.0),
        palette.text,
    );
    ui.add_space(12.0);
    egui::ScrollArea::vertical()
        .max_height((ui.ctx().content_rect().height() - 210.0).max(100.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(selected) = &cover.selection {
                    ui.ctx()
                        .include_bytes(selected.uri.clone(), selected.jpeg.clone());
                    ui.add(
                        egui::Image::new(selected.uri.clone())
                            .texture_options(crate::images::COVER_TEXTURE)
                            .fit_to_exact_size(egui::vec2(72.0, 72.0))
                            .alt_text(gettext(locale, "Selected playlist cover")),
                    );
                } else if let Some(url) = &existing_image {
                    ui.add(
                        egui::Image::new(url)
                            .texture_options(crate::images::COVER_TEXTURE)
                            .fit_to_exact_size(egui::vec2(72.0, 72.0))
                            .alt_text(gettext(locale, "Current playlist cover")),
                    );
                }
                ui.vertical(|ui| {
                    if cover.request.is_some() || cover.uploading.is_some() {
                        theme::spinner(ui, 18.0, palette.accent);
                        theme::text(
                            ui,
                            if cover.uploading.is_some() {
                                gettext(locale, "Uploading cover…")
                            } else {
                                gettext(locale, "Choosing cover…")
                            },
                            theme::regular(13.0),
                            palette.secondary,
                        );
                    } else {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Change cover"), false)
                            .clicked()
                        {
                            app.actions.push(Action::ChoosePlaylistCover(id.clone()));
                        }
                        if cover.selection.is_some()
                            && theme::pill_button(
                                ui,
                                &palette,
                                &gettext(locale, "Upload cover"),
                                true,
                            )
                            .clicked()
                        {
                            app.actions.push(Action::UploadPlaylistCover(id.clone()));
                        }
                    }
                });
            });
            if let Some(error) = &cover.error {
                ui.add(egui::Label::new(egui::RichText::new(error).color(palette.text)).wrap());
            }
            ui.add_space(10.0);
            theme::text(
                ui,
                gettext(locale, "Name"),
                theme::medium(13.0),
                palette.secondary,
            );
            text_field(
                ui,
                &palette,
                locale,
                "edit-name",
                name,
                &gettext(locale, "Playlist name"),
                true,
            );
            ui.add_space(10.0);
            theme::text(
                ui,
                gettext(locale, "Description"),
                theme::medium(13.0),
                palette.secondary,
            );
            Frame::new()
                .fill(palette.surface)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    super::widgets::text_edit(
                        ui,
                        locale,
                        egui::TextEdit::multiline(description)
                            .id(egui::Id::unique("edit-description"))
                            .hint_text(
                                egui::RichText::new(gettext(locale, "Optional description"))
                                    .color(palette.dim),
                            )
                            .font(theme::regular(14.0))
                            .frame(egui::Frame::NONE)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                // Unknown shows as off; only a change of the switch is sent, so
                // a playlist nothing has described keeps whatever it was.
                let mut shown = public.unwrap_or(false);
                if super::widgets::switch(
                    ui,
                    &palette,
                    &gettext(locale, "Public playlist"),
                    &mut shown,
                )
                .changed()
                {
                    *public = Some(shown);
                }
                theme::text(
                    ui,
                    gettext(locale, "Public playlist"),
                    theme::regular(14.0),
                    palette.text,
                );
            });
        });
    ui.add_space(20.0);
    let id = id.clone();
    let busy = busy || cover.uploading.is_some() || cover.request.is_some();
    let name_value = name.trim().to_string();
    let description_value = description.trim().to_string();
    let public_value = *public;
    buttons(ui, |ui| {
        if busy {
            theme::spinner(ui, 18.0, palette.accent);
        } else {
            if theme::pill_button(ui, &palette, &gettext(locale, "Save"), true).clicked()
                && !name_value.is_empty()
            {
                app.actions.push(Action::UpdatePlaylist {
                    id: id.clone(),
                    name: name_value.clone(),
                    description: description_value.clone(),
                    public: public_value,
                });
            }
            if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
                app.actions.push(Action::CloseDialog);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::duplicate_message;
    use crate::api::models::{PlayableItem, Track};
    use crate::i18n::Locale;

    fn song(uri: &str, name: &str) -> PlayableItem {
        PlayableItem::Track(Track {
            uri: uri.into(),
            name: name.into(),
            ..Default::default()
        })
    }

    #[test]
    fn duplicate_dialog_names_the_song() {
        let items = vec![song("spotify:track:honey", "Honey")];
        let message = duplicate_message(
            Locale::English,
            "The best music ever",
            &items,
            &["spotify:track:honey".into()],
        );

        assert_eq!(
            message,
            "“Honey” is already in “The best music ever”. Add it again?"
        );
    }

    #[test]
    fn duplicate_dialog_names_only_the_duplicates_in_a_selection() {
        let items = vec![
            song("spotify:track:honey", "Honey"),
            song("spotify:track:new", "New song"),
        ];
        let message = duplicate_message(
            Locale::English,
            "The best music ever",
            &items,
            &["spotify:track:honey".into()],
        );

        assert_eq!(
            message,
            "“Honey” is already in “The best music ever”. Add them anyway?"
        );
    }
}

/// A page's header cover, as large as the window allows, over the dimmed
/// page. A click anywhere, on the cover or around it, or Esc closes it.
fn cover_art(app: &mut App, ctx: &egui::Context, url: &str, shown: Option<&str>, title: &str) {
    let palette = app.palette;
    let side = cover_art_side(ctx.content_rect().size());
    let response = egui::Modal::new(egui::Id::unique("cover-art"))
        .frame(Frame::new().shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 40,
            spread: 0,
            color: palette.shadow,
        }))
        .backdrop_color(egui::Color32::from_black_alpha(if palette.dark {
            190
        } else {
            150
        }))
        .show(ctx, |ui| {
            let (rect, cover) =
                ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
            cover.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, title));
            super::widgets::paint_cover_with_thumbnail(
                ui,
                &palette,
                super::widgets::CoverSources {
                    requested: Some(url),
                    previous: shown,
                    ..Default::default()
                },
                rect,
                8.0,
                theme::Icon::Music,
                Some(app.backend.art()),
            );
            cover.clicked()
        });
    app.dialog_rect = Some(response.response.rect);
    if response.inner || response.should_close() {
        app.actions.push(Action::CloseDialog);
    }
}

/// The enlarged cover's side: as much of the window as leaves a margin
/// around it, and no larger than Spotify's largest artwork, 640 pixels wide.
fn cover_art_side(window: egui::Vec2) -> f32 {
    (window.x.min(window.y) - 96.0).clamp(120.0, 640.0)
}

#[cfg(test)]
mod cover_art_tests {
    use super::cover_art_side;

    #[test]
    fn the_enlarged_cover_fits_the_window_up_to_spotifys_largest_artwork() {
        assert_eq!(cover_art_side(egui::vec2(1240.0, 800.0)), 640.0);
        assert_eq!(cover_art_side(egui::vec2(760.0, 620.0)), 524.0);
        assert_eq!(cover_art_side(egui::vec2(100.0, 100.0)), 120.0);
    }
}

#[cfg(test)]
mod shortcuts_tests {
    use crate::app::{App, AppOptions};
    use crate::backend::Waker;
    use crate::model::Dialog;
    use crate::paths::AppDirs;
    use crate::settings::Settings;
    use crate::theme;

    /// The shortcuts list is taller than a laptop window, so it scrolls,
    /// and Done stays inside the dialog where it can be clicked.
    #[test]
    fn the_shortcuts_dialog_keeps_done_in_view_in_a_short_window() {
        for height in [800.0, 600.0, 480.0] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            theme::install(&ctx);
            let root = std::env::temp_dir().join(format!(
                "spotifast-shortcuts-done-{}-{height}",
                std::process::id()
            ));
            let mut app = App::new(
                &Waker::default(),
                AppDirs {
                    config: root.join("config"),
                    state: root.join("state"),
                    cache: root.join("cache"),
                },
                Settings::default(),
                AppOptions {
                    media_controls: false,
                    restore_sign_in: false,
                    tray: false,
                    autostart: false,
                },
            );
            app.dialog = Some(Dialog::Shortcuts);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, height));
            let mut tree = None;
            // Let the dialog fade in and settle on its measured height.
            for _ in 0..40 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| super::show(&mut app, ui.ctx()),
                );
                output.textures_delta.clear();
                tree = output.platform_output.accesskit_update;
            }
            let tree = tree.expect("an accessibility tree");
            let done = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.label() == Some("Done") && node.role() == egui::accesskit::Role::Button
                })
                .expect("the Done button")
                .1
                .bounds()
                .unwrap();
            let surface = app.dialog_rect.expect("the dialog's surface");
            assert!(
                done.y0 >= f64::from(surface.top()) && done.y1 <= f64::from(surface.bottom()),
                "Done at {done:?} lies outside the dialog {surface:?} in a window {height} tall"
            );
            assert!(
                done.y1 <= f64::from(height),
                "Done at {done:?} lies below a window {height} tall"
            );
        }
    }
}

/// Mod: shown while there is no network and nothing was read before.
const OFFLINE: &str = "Sin conexión. Se cargará cuando vuelva internet.";

/// Mod: a song's credits, as Spotify's "Show credits" lists them.
fn credits(app: &mut App, ui: &mut egui::Ui, uri: &str, title: &str) {
    let palette = app.palette;
    egui::Sides::new().shrink_left().show(
        ui,
        |ui| {
            theme::text(ui, "Créditos", theme::bold(20.0), palette.text);
        },
        |ui| {
            if theme::icon_button(
                ui,
                theme::Icon::X,
                18.0,
                palette.secondary,
                palette.text,
                "Cerrar",
            )
            .clicked()
            {
                app.actions.push(Action::CloseDialog);
            }
        },
    );
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(title)
                .font(theme::regular(14.0))
                .color(palette.secondary),
        )
        .wrap(),
    );
    ui.add_space(16.0);
    let state = app.credits.get(uri).cloned();
    match state {
        Some(crate::model::Loadable::Loaded(credits)) => {
            egui::ScrollArea::vertical()
                .id_salt("credits-scroll")
                .max_height(420.0)
                .show(ui, |ui| {
                    for role in &credits.roles {
                        theme::text(ui, role.title.clone(), theme::bold(16.0), palette.text);
                        ui.add_space(8.0);
                        for person in &role.people {
                            let response = match &person.artist_id {
                                Some(_) => {
                                    theme::link(ui, &person.name, theme::medium(14.0), palette.text)
                                }
                                None => ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&person.name)
                                            .font(theme::medium(14.0))
                                            .color(palette.text),
                                    )
                                    .selectable(false),
                                ),
                            };
                            if response.clicked()
                                && let Some(id) = &person.artist_id
                            {
                                app.actions.push(Action::CloseDialog);
                                app.actions
                                    .push(Action::Open(crate::model::Page::Artist(id.clone())));
                            }
                            if !person.roles.is_empty() {
                                theme::text(
                                    ui,
                                    person.roles.join(", "),
                                    theme::regular(13.0),
                                    palette.secondary,
                                );
                            }
                            ui.add_space(10.0);
                        }
                        ui.add_space(8.0);
                    }
                    if !credits.sources.is_empty() {
                        theme::text(ui, "Fuentes", theme::bold(16.0), palette.text);
                        ui.add_space(8.0);
                        for source in &credits.sources {
                            theme::text(
                                ui,
                                source.clone(),
                                theme::regular(14.0),
                                palette.secondary,
                            );
                            ui.add_space(4.0);
                        }
                    }
                });
        }
        Some(crate::model::Loadable::Failed(message)) => {
            theme::text(ui, message, theme::regular(14.0), palette.secondary);
        }
        // Nothing was asked while offline: say so rather than wait for ever.
        None if !app.network_reachable => {
            theme::text(ui, OFFLINE, theme::regular(14.0), palette.secondary);
        }
        state => {
            if state.is_none() {
                app.actions.push(Action::LoadCredits(uri.to_string()));
            }
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(palette.secondary));
                theme::text(
                    ui,
                    "Cargando créditos…",
                    theme::regular(14.0),
                    palette.secondary,
                );
            });
        }
    }
}

/// Mod: Spotify's "About the artist" window: photos, the place in the
/// world, the biography, the cities that listen most and the artist's links.
fn artist_about(app: &mut App, ui: &mut egui::Ui, id: &str) {
    use crate::model::Loadable;
    let palette = app.palette;
    let state = app.artist_about.get(id).cloned();
    let name = match &state {
        Some(Loadable::Loaded(about)) if !about.name.is_empty() => about.name.clone(),
        _ => app
            .known_artist(id)
            .map(|artist| artist.name.clone())
            .unwrap_or_else(|| "Información sobre el artista".to_string()),
    };
    egui::Sides::new().shrink_left().show(
        ui,
        |ui| {
            theme::text(ui, name, theme::bold(22.0), palette.text);
        },
        |ui| {
            if theme::icon_button(
                ui,
                theme::Icon::X,
                18.0,
                palette.secondary,
                palette.text,
                "Cerrar",
            )
            .clicked()
            {
                app.actions.push(Action::CloseDialog);
            }
        },
    );
    ui.add_space(12.0);
    let about = match state {
        Some(Loadable::Loaded(about)) => about,
        Some(Loadable::Failed(message)) => {
            theme::text(ui, message, theme::regular(14.0), palette.secondary);
            return;
        }
        None if !app.network_reachable => {
            theme::text(ui, OFFLINE, theme::regular(14.0), palette.secondary);
            return;
        }
        state => {
            if state.is_none() {
                app.actions.push(Action::LoadArtistAbout(id.to_string()));
            }
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(palette.secondary));
                theme::text(ui, "Cargando…", theme::regular(14.0), palette.secondary);
            });
            return;
        }
    };
    let room = (ui.ctx().content_rect().height() * 0.72).max(240.0);
    egui::ScrollArea::vertical()
        .id_salt("artist-about-scroll")
        .max_height(room)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let width = ui.available_width();
            // The photos, one at a time, with arrows to go through them.
            let photos: Vec<&String> = about.images.iter().chain(about.avatar.iter()).collect();
            if !photos.is_empty() {
                let index_id = ui.scope_id().with(("artist-about-photo", id));
                let mut index: usize = ui.data(|data| data.get_temp(index_id)).unwrap_or(0);
                index = index.min(photos.len() - 1);
                let height = (width * 0.56).round();
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                super::widgets::paint_cover(
                    ui,
                    &palette,
                    Some(photos[index].as_str()),
                    rect,
                    8.0,
                    theme::Icon::User,
                    Some(app.backend.art()),
                );
                if photos.len() > 1 {
                    let arrow = |ui: &mut egui::Ui, center: egui::Pos2, icon: theme::Icon| {
                        let hit = egui::Rect::from_center_size(center, egui::Vec2::splat(36.0));
                        let response = ui
                            .interact(
                                hit,
                                ui.scope_id().with(("artist-about-arrow", center.x as i32)),
                                egui::Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().circle_filled(
                            center,
                            18.0,
                            egui::Color32::from_black_alpha(if response.hovered() {
                                200
                            } else {
                                140
                            }),
                        );
                        icon.image(egui::Color32::WHITE, 16.0).paint_at(
                            ui,
                            egui::Rect::from_center_size(center, egui::Vec2::splat(16.0)),
                        );
                        response.clicked()
                    };
                    let y = rect.center().y;
                    if arrow(
                        ui,
                        egui::pos2(rect.left() + 28.0, y),
                        theme::Icon::ChevronLeft,
                    ) {
                        index = (index + photos.len() - 1) % photos.len();
                    }
                    if arrow(
                        ui,
                        egui::pos2(rect.right() - 28.0, y),
                        theme::Icon::ChevronRight,
                    ) {
                        index = (index + 1) % photos.len();
                    }
                    ui.data_mut(|data| data.insert_temp(index_id, index));
                }
                ui.add_space(16.0);
            }

            // The numbers, as Spotify lists them beside the biography.
            let mut stats = Vec::new();
            if let Some(rank) = about.world_rank {
                stats.push((format!("#{rank}"), "en el mundo".to_string()));
            }
            if let Some(listeners) = about.monthly_listeners {
                stats.push((
                    crate::util::format_count(listeners),
                    "oyentes mensuales".to_string(),
                ));
            }
            if let Some(followers) = about.followers {
                stats.push((
                    crate::util::format_count(followers),
                    "seguidores".to_string(),
                ));
            }
            if about.verified {
                stats.push(("✔".to_string(), "Artista verificado".to_string()));
            }
            if !stats.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(28.0, 8.0);
                    for (value, label) in &stats {
                        ui.vertical(|ui| {
                            theme::text(ui, value.clone(), theme::bold(20.0), palette.text);
                            theme::text(ui, label.clone(), theme::regular(13.0), palette.secondary);
                        });
                    }
                });
                ui.add_space(18.0);
            }

            if theme::link(
                ui,
                "Ir al perfil del artista",
                theme::bold(14.0),
                palette.text,
            )
            .clicked()
            {
                app.actions.push(Action::CloseDialog);
                app.actions
                    .push(Action::Open(crate::model::Page::Artist(id.to_string())));
            }
            ui.add_space(14.0);
            if about.biography.is_empty() {
                theme::text(
                    ui,
                    "Este artista no tiene biografía en Spotify.",
                    theme::regular(14.0),
                    palette.secondary,
                );
            } else {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&about.biography)
                            .font(theme::regular(15.0))
                            .color(palette.text),
                    )
                    .wrap(),
                );
            }

            if !about.cities.is_empty() {
                ui.add_space(22.0);
                theme::text(ui, "Dónde le escuchan más", theme::bold(16.0), palette.text);
                ui.add_space(8.0);
                for city in about.cities.iter().take(5) {
                    let place = if city.country.is_empty() {
                        city.city.clone()
                    } else {
                        format!("{}, {}", city.city, city.country)
                    };
                    theme::text(ui, place, theme::semibold(14.0), palette.text);
                    theme::text(
                        ui,
                        format!("{} oyentes", crate::util::format_count(city.listeners)),
                        theme::regular(13.0),
                        palette.secondary,
                    );
                    ui.add_space(8.0);
                }
            }

            if !about.links.is_empty() {
                ui.add_space(14.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    for (name, url) in &about.links {
                        let label = super::now_playing::link_name(name);
                        if theme::link(ui, &label, theme::bold(14.0), palette.text).clicked() {
                            app.actions.push(Action::OpenUrl(url.clone()));
                        }
                    }
                });
            }
            ui.add_space(4.0);
        });
}

#[cfg(test)]
mod mod_tests {
    use super::*;
    use crate::api::models::{PlayableItem, Track};

    #[test]
    fn only_the_songs_not_held_are_new_and_each_once() {
        let song = |id: &str| {
            PlayableItem::Track(Track {
                uri: format!("spotify:track:{id}"),
                ..Track::default()
            })
        };
        let items = [song("a"), song("b"), song("c"), song("b")];
        let new = not_held(&items, &["spotify:track:a".into()]);
        let uris: Vec<&str> = new.iter().map(PlayableItem::uri).collect();
        assert_eq!(uris, ["spotify:track:b", "spotify:track:c"]);
        assert!(not_held(&items[..1], &["spotify:track:a".into()]).is_empty());
        assert_eq!(
            some_held_message("Gym", 12, 9),
            "3 de las 12 canciones ya están en “Gym”. Faltan 9."
        );
    }
}
