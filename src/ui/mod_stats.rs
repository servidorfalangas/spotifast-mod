//! Mod: the listening statistics window and the sleep timer's.

use egui::{Align2, CornerRadius, Rect, Sense, pos2, vec2};

use crate::api::models::pick_image;
use crate::app::App;
use crate::mod_stats::{Row, Span, Summary, local_day, local_hour};
use crate::model::{Action, Loadable, Page, Sleep};
use crate::theme::{self, Icon, Palette};

use super::widgets;

fn heading(app: &mut App, ui: &mut egui::Ui, title: &str) {
    let palette = app.palette;
    egui::Sides::new().shrink_left().show(
        ui,
        |ui| theme::text(ui, title, theme::bold(20.0), palette.text),
        |ui| {
            if theme::icon_button(ui, Icon::X, 18.0, palette.secondary, palette.text, "Cerrar")
                .clicked()
            {
                app.actions.push(Action::CloseDialog);
            }
        },
    );
    ui.add_space(12.0);
}

/// "3 h 20", or minutes alone under an hour. From ten hours on the
/// minutes say little and would not fit their box.
fn length(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) if hours < 10 && minutes > 0 => format!("{hours} h {minutes:02}"),
        (hours, _) => format!("{hours} h"),
    }
}

pub fn dialog(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    heading(app, ui, "Tus estadísticas");
    let span_id = egui::Id::unique("mod-stats-span");
    let mut span = ui
        .data(|data| data.get_temp::<Span>(span_id))
        .unwrap_or_default();
    // Asked when the window opens and when another span is chosen, so an
    // answer that failed is not asked for again on every frame.
    let asked_id = egui::Id::unique("mod-stats-asked");
    let frame = ui.ctx().cumulative_frame_nr();
    let asked = ui.data(|data| data.get_temp::<(Span, u64)>(asked_id));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (value, label) in Span::ALL {
            if theme::soft_button(ui, &palette, None, label, span == value).clicked() {
                span = value;
            }
        }
    });
    if !asked.is_some_and(|(held, last)| held == span && last + 2 >= frame) {
        app.request_stats(span.period());
    }
    ui.data_mut(|data| {
        data.insert_temp(span_id, span);
        data.insert_temp(asked_id, (span, frame));
    });
    ui.add_space(14.0);
    let now = jiff::Timestamp::now().as_second();
    // Counting thousands of plays on every frame would be wasted work: the
    // answer is kept until the span or the number of plays changes.
    let key = (span, app.stats.len());
    let held_id = egui::Id::unique("mod-stats-summary");
    let held = ui.data(|data| {
        data.get_temp::<((Span, usize), std::sync::Arc<Summary>)>(held_id)
            .filter(|(held, _)| *held == key)
    });
    let summary = match held {
        Some((_, summary)) => summary,
        None => {
            let summary = std::sync::Arc::new(app.stats.summary(span, now, local_hour));
            ui.data_mut(|data| data.insert_temp(held_id, (key, summary.clone())));
            summary
        }
    };
    let period = span.period().index();
    let songs = spotify_rows(&app.home.top_tracks_by_period[period], |track| Row {
        name: track.name.clone(),
        detail: track
            .artists
            .iter()
            .map(|artist| artist.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        image: track
            .album
            .as_ref()
            .and_then(|album| pick_image(&album.images, 80))
            .map(str::to_string),
        target: Some(track.uri.clone()),
        plays: 0,
    });
    let artists = spotify_rows(&app.stats_artists[period], |artist| Row {
        name: artist.name.clone(),
        detail: String::new(),
        image: pick_image(&artist.images, 80).map(str::to_string),
        target: Some(artist.id.clone()),
        plays: 0,
    });
    egui::ScrollArea::vertical()
        // Each span starts at its top.
        .id_salt(("mod-stats-scroll", period))
        .max_height(520.0)
        .show(ui, |ui| {
            // Room for the scroll bar, which would cover the figures.
            ui.set_width(ui.available_width() - 14.0);
            for (title, rows, here, of_artists) in [
                ("Tus canciones", songs, &summary.top_songs, false),
                ("Tus artistas", artists, &summary.top_artists, true),
            ] {
                match rows {
                    Some(Ok(rows)) if !rows.is_empty() => {
                        ranking(app, ui, title, &rows, of_artists);
                    }
                    None => {
                        theme::text(ui, title, theme::bold(16.0), palette.text);
                        ui.add_space(6.0);
                        widgets::loading_row(ui, &palette, app.locale);
                    }
                    // Without Spotify's answer, what was counted here.
                    _ => ranking(app, ui, title, here, of_artists),
                }
                ui.add_space(18.0);
            }
            theme::text(ui, "En este ordenador", theme::bold(16.0), palette.text);
            ui.add_space(4.0);
            let since = match app.stats.first() {
                None => "Todavía no he contado ninguna canción: cuenta cada una que escuches \
                         al menos 30 segundos."
                    .to_string(),
                Some(first) if app.stats.all_recent(now) => format!(
                    "Cuento desde el {}, así que de momento sale lo mismo en los tres periodos.",
                    local_day(first)
                ),
                Some(first) => format!("Cuento desde el {}.", local_day(first)),
            };
            ui.add(
                egui::Label::new(
                    egui::RichText::new(since)
                        .font(theme::regular(13.0))
                        .color(palette.secondary),
                )
                .wrap(),
            );
            if !app.stats.is_empty() {
                ui.add_space(10.0);
                figures(ui, &palette, &summary);
                ui.add_space(16.0);
                theme::text(
                    ui,
                    "A qué horas escuchas",
                    theme::semibold(14.0),
                    palette.text,
                );
                ui.add_space(10.0);
                hours(ui, &palette, &summary.hours);
            }
            ui.add_space(6.0);
        });
}

/// Spotify's ranking as rows: `None` while it is on its way.
fn spotify_rows<T>(
    held: &Loadable<Vec<T>>,
    row: impl Fn(&T) -> Row,
) -> Option<Result<Vec<Row>, ()>> {
    match held {
        Loadable::Loaded(items) => Some(Ok(items.iter().take(10).map(row).collect())),
        Loadable::Failed(_) | Loadable::NotLoaded => Some(Err(())),
        Loadable::Loading => None,
    }
}

fn figures(ui: &mut egui::Ui, palette: &Palette, summary: &Summary) {
    let gap = 10.0;
    let width = ((ui.available_width() - 3.0 * gap) / 4.0).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (figure, label) in [
            (length(summary.minutes), "escuchando"),
            (summary.plays.to_string(), "escuchas"),
            (summary.songs.to_string(), "canciones"),
            (summary.artists.to_string(), "artistas"),
        ] {
            let (rect, _) = ui.allocate_exact_size(vec2(width, 70.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), palette.surface);
            ui.painter().text(
                pos2(rect.left() + 12.0, rect.top() + 25.0),
                Align2::LEFT_CENTER,
                figure,
                theme::bold(18.0),
                palette.text,
            );
            ui.painter().text(
                pos2(rect.left() + 12.0, rect.top() + 49.0),
                Align2::LEFT_CENTER,
                label,
                theme::regular(13.0),
                palette.secondary,
            );
        }
    });
}

fn ranking(app: &mut App, ui: &mut egui::Ui, title: &str, rows: &[Row], artists: bool) {
    let palette = app.palette;
    theme::text(ui, title, theme::bold(16.0), palette.text);
    ui.add_space(6.0);
    let most = rows.first().map_or(1, |row| row.plays).max(1) as f32;
    for (index, row) in rows.iter().enumerate() {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
        if ui.is_rect_visible(rect) {
            // The bar behind the row says how far it is from the first.
            let bar = Rect::from_min_size(
                rect.min + vec2(0.0, 2.0),
                vec2(rect.width() * row.plays as f32 / most, 44.0),
            );
            ui.painter()
                .rect_filled(bar, CornerRadius::same(6), palette.surface);
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), palette.surface_hover);
            }
            let middle = rect.center().y;
            ui.painter().text(
                pos2(rect.left() + 20.0, middle),
                Align2::CENTER_CENTER,
                (index + 1).to_string(),
                theme::bold(15.0),
                palette.secondary,
            );
            let art = Rect::from_center_size(pos2(rect.left() + 56.0, middle), vec2(36.0, 36.0));
            widgets::paint_cover(
                ui,
                &palette,
                row.image.as_deref(),
                art,
                4.0,
                if artists { Icon::User } else { Icon::Music },
                Some(app.backend.art()),
            );
            // Spotify ranks, but does not say how many times.
            let plays = match row.plays {
                0 => String::new(),
                1 => "1 vez".to_string(),
                plays => format!("{plays} veces"),
            };
            let plays = ui.painter().text(
                pos2(rect.right() - 12.0, middle),
                Align2::RIGHT_CENTER,
                plays,
                theme::medium(13.0),
                palette.secondary,
            );
            let left = art.right() + 12.0;
            let room = plays.left() - left - 12.0;
            let line = |ui: &egui::Ui, text: &str, font, color| {
                crate::bidi::layout(
                    ui.painter(),
                    text,
                    font,
                    color,
                    room,
                    1,
                    Some(crate::bidi::ELLIPSIS),
                )
            };
            let name = line(ui, &row.name, theme::semibold(14.0), palette.text);
            if row.detail.is_empty() {
                let top = middle - name.size().y / 2.0;
                ui.painter().galley(pos2(left, top), name, palette.text);
            } else {
                let detail = line(ui, &row.detail, theme::regular(13.0), palette.secondary);
                ui.painter()
                    .galley(pos2(left, rect.top() + 6.0), name, palette.text);
                ui.painter()
                    .galley(pos2(left, rect.top() + 25.0), detail, palette.secondary);
            }
        }
        if let Some(target) = &row.target {
            let response = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if artists { "Ver artista" } else { "Reproducir" });
            if response.clicked() {
                app.actions.push(Action::CloseDialog);
                app.actions.push(if artists {
                    Action::Open(Page::Artist(target.clone()))
                } else {
                    Action::PlayUris {
                        uris: vec![target.clone()],
                        index: 0,
                    }
                });
            }
        }
    }
}

fn hours(ui: &mut egui::Ui, palette: &Palette, hours: &[u32; 24]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
    let most = hours.iter().copied().max().unwrap_or(1).max(1) as f32;
    let step = rect.width() / 24.0;
    let floor = rect.bottom() - 20.0;
    for (hour, plays) in hours.iter().enumerate() {
        let left = rect.left() + step * hour as f32;
        let height = (floor - rect.top()) * *plays as f32 / most;
        let bar = Rect::from_min_max(
            pos2(left + 2.0, floor - height.max(2.0)),
            pos2(left + step - 2.0, floor),
        );
        let color = if *plays as f32 == most {
            palette.accent
        } else {
            palette.surface_hover
        };
        ui.painter().rect_filled(bar, CornerRadius::same(2), color);
        if hour % 6 == 0 {
            ui.painter().text(
                pos2(left + 2.0, rect.bottom()),
                Align2::LEFT_BOTTOM,
                format!("{hour}:00"),
                theme::regular(12.0),
                palette.secondary,
            );
        }
    }
}

pub fn sleep_dialog(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    heading(app, ui, "Temporizador de apagado");
    let state = match &app.sleep {
        Some(Sleep::At(at)) => format!(
            "La música se parará en {} min.",
            at.saturating_duration_since(std::time::Instant::now())
                .as_secs()
                .div_ceil(60)
        ),
        Some(Sleep::AfterSong(_)) => "La música se parará al acabar esta canción.".to_string(),
        None => "¿Cuándo quieres que se pare la música?".to_string(),
    };
    theme::text(ui, state, theme::regular(14.0), palette.secondary);
    ui.add_space(14.0);
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for minutes in [5u64, 15, 30, 45, 60, 90] {
            let label = format!("{minutes} min");
            if theme::soft_button(ui, &palette, None, &label, false).clicked() {
                let at = std::time::Instant::now() + std::time::Duration::from_secs(minutes * 60);
                chosen = Some(Some(Sleep::At(at)));
            }
        }
        if let Some(now) = app.now_playing()
            && theme::soft_button(ui, &palette, None, "Al acabar la canción", false).clicked()
        {
            chosen = Some(Some(Sleep::AfterSong(now.uri)));
        }
    });
    if app.sleep.is_some() {
        ui.add_space(14.0);
        if theme::pill_button(ui, &palette, "Quitar temporizador", false).clicked() {
            chosen = Some(None);
        }
    }
    if let Some(sleep) = chosen {
        app.actions.push(Action::SetSleep(sleep));
    }
}
