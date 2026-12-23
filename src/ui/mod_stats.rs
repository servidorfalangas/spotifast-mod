//! Mod: the listening statistics page and the sleep timer's window.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, CornerRadius, Rect, Sense, pos2, vec2};

use crate::api::models::pick_image;
use crate::app::App;
use crate::mod_stats::{
    Always, Bar, Row, Span, Summary, day_name, local_day, local_hour, long_day_name, weekday,
};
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Summary,
    Songs,
    Artists,
    Albums,
    Genres,
    Habits,
}

/// What the page is showing, kept while the program is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct View {
    span: Span,
    tab: Tab,
    /// Whether a ranking is the one counted here instead of Spotify's.
    counted: bool,
}

/// 1234567 as "1.234.567".
fn number(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

/// "3 h 20", or minutes alone under an hour. From ten hours on the
/// minutes say little.
fn length(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) if hours < 10 && minutes > 0 => format!("{hours} h {minutes:02}"),
        (hours, _) => format!("{} h", number(hours.into())),
    }
}

fn times(plays: u32) -> String {
    match plays {
        0 => String::new(),
        1 => "1 vez".to_string(),
        plays => format!("{} veces", number(plays.into())),
    }
}

pub fn page(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let ctx = ui.ctx().clone();
    app.stats.poll(&ctx);
    let view_id = egui::Id::unique("mod-stats-view");
    let mut view = ui
        .data(|data| data.get_temp::<View>(view_id))
        .unwrap_or_default();
    ui.add_space(12.0);
    theme::text(ui, "Tus estadísticas", theme::bold(30.0), palette.text);
    ui.add_space(12.0);
    if app.stats.fm.is_offered() {
        theme::text(
            ui,
            "¿Tienes stats.fm? Trae de ahí todos tus años",
            theme::semibold(15.0),
            palette.text,
        );
        ui.add_space(8.0);
        stats_fm_form(app, ui, true);
        ui.add_space(20.0);
    }
    if let Some(span) = widgets::chips(ui, &palette, &Span::ALL, view.span) {
        view.span = span;
    }
    ui.add_space(8.0);
    let tabs = [
        (Tab::Summary, "Resumen"),
        (Tab::Songs, "Canciones"),
        (Tab::Artists, "Artistas"),
        (Tab::Albums, "Álbumes"),
        (Tab::Genres, "Géneros y épocas"),
        (Tab::Habits, "Costumbres"),
    ];
    tab_row(ui, &palette, &tabs, &mut view.tab);
    ui.add_space(22.0);

    // Asked when the page opens and when another span is chosen, so an
    // answer that failed is not asked for again on every frame.
    let asked_id = egui::Id::unique("mod-stats-asked");
    let frame = ctx.cumulative_frame_nr();
    let asked = ui.data(|data| data.get_temp::<(Span, u64)>(asked_id));
    // What stats.fm knows is not asked of Spotify, which limits how much it
    // can be asked.
    let connected = app.stats.fm.account().is_some();
    if connected {
        let proxy = app
            .settings
            .proxy_config()
            .unwrap_or_else(crate::settings::ProxyConfig::Invalid);
        app.stats.fm.want(view.span, &proxy, &ctx);
    }
    let failed = app.stats.fm.error(view.span).map(str::to_string);
    let theirs = connected && failed.is_none();
    if !theirs && !asked.is_some_and(|(held, last)| held == view.span && last + 2 >= frame) {
        app.request_stats(view.span.period());
    }
    // Counting thousands of plays on every frame would be wasted work: the
    // answers are kept until the span, the plays or the day change.
    let now = jiff::Timestamp::now().as_second();
    let today = local_day(now);
    let version = app.stats.version() + app.stats.fm.version();
    let key = (view.span, version, today);
    let held_id = egui::Id::unique("mod-stats-summary");
    type Held = ((Span, u64, i64), Arc<Summary>, Arc<Always>);
    let held = ui.data(|data| data.get_temp::<Held>(held_id));
    let (summary, always) = match held {
        Some((held, summary, always)) if held == key => (summary, always),
        held => {
            let (mut summary, always) = match app.stats.fm.summary(view.span, today) {
                Some((summary, always)) => (summary, Arc::new(always)),
                None => {
                    let always = held
                        .filter(|((_, held, day), ..)| (*held, *day) == (key.1, key.2))
                        .map(|(_, _, always)| always)
                        .unwrap_or_else(|| Arc::new(app.stats.always(now, local_day)));
                    let summary = app.stats.summary(view.span, now, local_day, local_hour);
                    (summary, always)
                }
            };
            faces(app, &mut summary);
            let summary = Arc::new(summary);
            ui.data_mut(|data| data.insert_temp(held_id, (key, summary.clone(), always.clone())));
            (summary, always)
        }
    };
    ui.data_mut(|data| {
        data.insert_temp(asked_id, (view.span, frame));
        data.insert_temp(view_id, view);
    });

    if let Some(error) = failed {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
            note(ui, &palette, &error);
            if theme::link(ui, "Reintentar", theme::semibold(13.5), palette.text).clicked() {
                app.stats.fm.refresh();
            }
        });
        ui.add_space(16.0);
    } else if theirs && !summary.stats_fm {
        widgets::loading_row(ui, &palette, app.locale);
        ui.data_mut(|data| data.insert_temp(view_id, view));
        return;
    }
    match view.tab {
        Tab::Summary => overview(app, ui, &mut view, &summary, &always),
        Tab::Songs | Tab::Artists => ranking_tab(app, ui, &mut view, &summary),
        Tab::Albums => {
            note(
                ui,
                &palette,
                if summary.stats_fm {
                    FROM_STATS_FM
                } else {
                    "Spotify no da una lista de álbumes, así que son los que he contado yo."
                },
            );
            ui.add_space(14.0);
            if summary.top_albums.is_empty() {
                nothing_yet(ui, &palette);
            }
            ranking(app, ui, &summary.top_albums, Of::Albums, 50);
        }
        Tab::Genres => genres_tab(app, ui, view.span, &summary),
        Tab::Habits => habits(ui, &palette, &summary, &always),
    }
    if view.tab == Tab::Summary {
        ui.add_space(34.0);
        sources(app, ui, view.span);
    }
    ui.data_mut(|data| data.insert_temp(view_id, view));
}

const FROM_STATS_FM: &str = "Según stats.fm.";

/// Where the stats.fm user is typed; `offer` adds a way to turn it down.
fn stats_fm_form(app: &mut App, ui: &mut egui::Ui, offer: bool) {
    let palette = app.palette;
    let mut go = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        let field = egui::Frame::new()
            .fill(palette.surface)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                widgets::text_edit(
                    ui,
                    app.locale,
                    egui::TextEdit::singleline(&mut app.stats.fm.typed)
                        .id(egui::Id::unique("mod-statsfm-user"))
                        .hint_text(
                            egui::RichText::new("Tu usuario o el enlace de tu perfil")
                                .color(palette.dim),
                        )
                        .font(theme::regular(14.0))
                        .frame(egui::Frame::NONE)
                        .desired_width(250.0),
                )
            })
            .inner;
        go |= field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if app.stats.fm.is_connecting() {
            theme::spinner(ui, 18.0, palette.secondary);
            note(ui, &palette, "Buscándote…");
        } else {
            go |= theme::soft_button(ui, &palette, None, "Conectar", false).clicked();
            if offer
                && theme::link(ui, "Ahora no", theme::semibold(13.5), palette.secondary).clicked()
            {
                app.stats.fm.decline();
            }
        }
    });
    ui.add_space(6.0);
    let hint = app.stats.fm.connect_error.clone().unwrap_or_else(|| {
        "Si entras en stats.fm con Spotify, prueba a dejarlo vacío. Tu perfil tiene que ser público. \
         No hace falta contraseña."
            .to_string()
    });
    note(ui, &palette, &hint);
    if go {
        let spotify = app.user.as_ref().map(|user| user.id.clone());
        let proxy = app
            .settings
            .proxy_config()
            .unwrap_or_else(crate::settings::ProxyConfig::Invalid);
        let ctx = ui.ctx().clone();
        app.stats.fm.connect(spotify.as_deref(), &proxy, &ctx);
    }
}

/// Tabs as plain words with a line under the chosen one, so they do not read
/// as more of the chips above.
fn tab_row(ui: &mut egui::Ui, palette: &Palette, tabs: &[(Tab, &str)], current: &mut Tab) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(22.0, 4.0);
        for (tab, label) in tabs {
            let chosen = tab == current;
            let color = if chosen { palette.text } else { palette.secondary };
            let galley =
                ui.painter()
                    .layout_no_wrap((*label).to_string(), theme::semibold(15.0), color);
            let (rect, response) =
                ui.allocate_exact_size(vec2(galley.size().x, 34.0), Sense::click());
            let color = if response.hovered() { palette.text } else { color };
            ui.painter().galley_with_override_text_color(
                pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
                galley,
                color,
            );
            if chosen {
                ui.painter().rect_filled(
                    Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max),
                    CornerRadius::same(1),
                    palette.accent,
                );
            }
            theme::focus_ring(ui, &response);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Tab, true, chosen, *label)
            });
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *current = *tab;
            }
        }
    });
}

/// Fills in the artists' photos and the covers this computer has not kept,
/// from the rankings Spotify already gave.
fn faces(app: &App, summary: &mut Summary) {
    let mut artists: HashMap<&str, (&str, Option<&str>)> = HashMap::new();
    for held in &app.stats_artists {
        for artist in held.get().into_iter().flatten() {
            artists.insert(
                &artist.name,
                (&artist.id, pick_image(&artist.images, 160)),
            );
        }
    }
    let mut songs: HashMap<(&str, &str), &str> = HashMap::new();
    let mut albums: HashMap<(&str, &str), (&str, Option<&str>)> = HashMap::new();
    for index in 0..app.home.top_songs_by_period.len() {
        for track in tracks(app, index).get().into_iter().flatten() {
            let (Some(artist), Some(album)) = (track.artists.first(), &track.album) else {
                continue;
            };
            let image = pick_image(&album.images, 160);
            if let Some(image) = image {
                songs.insert((&artist.name, &track.name), image);
            }
            albums.insert((&artist.name, &album.name), (&album.id, image));
        }
    }
    for row in summary.top_artists.iter_mut().chain(&mut summary.found) {
        if let Some((id, image)) = artists.get(row.name.as_str()) {
            row.target.get_or_insert_with(|| (*id).to_string());
            if let Some(image) = image {
                row.image = Some((*image).to_string());
            }
        }
    }
    for row in &mut summary.top_songs {
        if row.image.is_none() {
            row.image = songs
                .get(&(row.detail.as_str(), row.name.as_str()))
                .map(|image| (*image).to_string());
        }
    }
    for row in &mut summary.top_albums {
        if let Some((id, image)) = albums.get(&(row.detail.as_str(), row.name.as_str())) {
            row.target = Some((*id).to_string()).filter(|id| !id.is_empty());
            if row.image.is_none() {
                row.image = image.map(str::to_string);
            }
        }
    }
}

/// Spotify's whole ranking of songs, or the first ones Home already has while
/// it comes.
fn tracks(app: &App, index: usize) -> &Loadable<Vec<crate::api::models::Track>> {
    let whole = &app.home.top_songs_by_period[index];
    let short = &app.home.top_tracks_by_period[index];
    if whole.get().is_none() && short.get().is_some() {
        short
    } else {
        whole
    }
}

fn spotify_songs(app: &App, span: Span) -> Option<Result<Vec<Row>, ()>> {
    spotify_rows(
        tracks(app, span.period().index()),
        |track| Row {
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
                .and_then(|album| pick_image(&album.images, 160))
                .map(str::to_string),
            target: Some(track.uri.clone()),
            ..Row::default()
        },
    )
}

fn spotify_artists(app: &App, span: Span) -> Option<Result<Vec<Row>, ()>> {
    spotify_rows(&app.stats_artists[span.period().index()], |artist| Row {
        name: artist.name.clone(),
        image: pick_image(&artist.images, 160).map(str::to_string),
        target: Some(artist.id.clone()),
        ..Row::default()
    })
}

/// Spotify's ranking as rows: `None` while it is on its way.
fn spotify_rows<T>(
    held: &Loadable<Vec<T>>,
    row: impl Fn(&T) -> Row,
) -> Option<Result<Vec<Row>, ()>> {
    match held {
        Loadable::Loaded(items) => Some(Ok(items.iter().map(row).collect())),
        Loadable::Failed(_) | Loadable::NotLoaded => Some(Err(())),
        Loadable::Loading => None,
    }
}

/// Spotify's ranking or the one counted here. Spotify's knows every device,
/// so it goes first until its whole history has been brought in; a week and
/// "ever" are only known here.
fn rows_for(
    app: &App,
    span: Span,
    summary: &Summary,
    of: Of,
    counted: bool,
) -> (Option<Vec<Row>>, bool) {
    let here = match of {
        Of::Songs => &summary.top_songs,
        Of::Artists => &summary.top_artists,
        Of::Albums => &summary.top_albums,
    };
    if summary.stats_fm {
        return (Some(here.clone()), true);
    }
    if (counted || app.stats.has_import() || span == Span::Week) && !here.is_empty() {
        return (Some(here.clone()), true);
    }
    let theirs = match of {
        Of::Songs => spotify_songs(app, span),
        Of::Artists => spotify_artists(app, span),
        Of::Albums => Some(Err(())),
    };
    match theirs {
        None => (None, false),
        Some(Ok(rows)) if !rows.is_empty() => (Some(rows), false),
        _ => (Some(here.clone()), true),
    }
}

fn overview(
    app: &mut App,
    ui: &mut egui::Ui,
    view: &mut View,
    summary: &Arc<Summary>,
    always: &Always,
) {
    let palette = app.palette;
    if app.stats.is_empty() && !summary.stats_fm {
        note(
            ui,
            &palette,
            "Todavía no he contado ninguna canción: cuenta cada una que escuches al menos \
             30 segundos. Mientras tanto, esto es lo que dice Spotify.",
        );
    } else {
        figures(ui, &palette, view.span, summary);
        ui.add_space(20.0);
        bars(ui, &palette, &summary.bars, 130.0);
    }
    ui.add_space(30.0);
    let gap = 36.0;
    let wide = ui.available_width() > 720.0;
    let mut open = None;
    let width = if wide {
        ((ui.available_width() - gap) / 2.0).floor()
    } else {
        ui.available_width()
    };
    let mut side = |app: &mut App, ui: &mut egui::Ui, title: &str, of: Of, tab: Tab| {
        ui.set_width(width);
        egui::Sides::new().show(
            ui,
            |ui| theme::text(ui, title, theme::bold(19.0), palette.text),
            |ui| {
                if theme::link(ui, "Ver todos", theme::semibold(13.0), palette.secondary).clicked()
                {
                    open = Some(tab);
                }
            },
        );
        ui.add_space(8.0);
        match rows_for(app, view.span, summary, of, false).0 {
            None => widgets::loading_row(ui, &palette, app.locale),
            Some(rows) if rows.is_empty() => nothing_yet(ui, &palette),
            Some(rows) => ranking(app, ui, &rows, of, 5),
        }
    };
    if wide {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| side(app, ui, "Tus canciones", Of::Songs, Tab::Songs));
            ui.vertical(|ui| side(app, ui, "Tus artistas", Of::Artists, Tab::Artists));
        });
    } else {
        side(app, ui, "Tus canciones", Of::Songs, Tab::Songs);
        ui.add_space(26.0);
        side(app, ui, "Tus artistas", Of::Artists, Tab::Artists);
    }
    if let Some(tab) = open {
        view.tab = tab;
    }
    let genres = genres(app, view.span, summary);
    if !genres.is_empty() {
        ui.add_space(30.0);
        theme::text(ui, "Lo que más suena", theme::bold(19.0), palette.text);
        ui.add_space(10.0);
        shares(ui, &palette, &genres[..genres.len().min(5)]);
    }
    if !app.stats.is_empty() || summary.stats_fm {
        ui.add_space(30.0);
        theme::text(ui, "Curiosidades", theme::bold(19.0), palette.text);
        ui.add_space(8.0);
        facts(ui, &palette, view.span, summary, always);
    }
}

fn ranking_tab(app: &mut App, ui: &mut egui::Ui, view: &mut View, summary: &Summary) {
    let palette = app.palette;
    let of = if view.tab == Tab::Songs {
        Of::Songs
    } else {
        Of::Artists
    };
    let here = if of == Of::Songs {
        !summary.top_songs.is_empty()
    } else {
        !summary.top_artists.is_empty()
    };
    let (rows, counted) = rows_for(app, view.span, summary, of, view.counted);
    if here && view.span != Span::Week && !app.stats.has_import() && !summary.stats_fm {
        if let Some(counted) = widgets::chips(
            ui,
            &palette,
            &[(false, "Según Spotify"), (true, "Contadas aquí")],
            view.counted,
        ) {
            view.counted = counted;
        }
        ui.add_space(8.0);
    }
    let words = if summary.stats_fm {
        FROM_STATS_FM
    } else if counted {
        "Con las veces que las he contado yo."
    } else if view.span == Span::All {
        "Spotify solo mira el último año, y no dice cuántas veces."
    } else {
        "Es el orden que da Spotify con todos tus aparatos. No dice cuántas veces."
    };
    note(ui, &palette, words);
    ui.add_space(12.0);
    match rows {
        None => widgets::loading_row(ui, &palette, app.locale),
        Some(rows) if rows.is_empty() => nothing_yet(ui, &palette),
        Some(rows) => {
            if of == Of::Songs {
                let uris: Vec<String> = rows.iter().filter_map(|row| row.target.clone()).collect();
                if !uris.is_empty()
                    && theme::pill_button(ui, &palette, "Reproducir todas", true).clicked()
                {
                    app.actions.push(Action::PlayUris { uris, index: 0 });
                }
                ui.add_space(12.0);
            }
            ranking(app, ui, &rows, of, 100);
        }
    }
    if of == Of::Artists && !summary.found.is_empty() {
        ui.add_space(30.0);
        theme::text(
            ui,
            "Descubiertos en este tiempo",
            theme::bold(19.0),
            palette.text,
        );
        ui.add_space(8.0);
        ranking(app, ui, &summary.found, Of::Artists, 12);
    }
}

fn note(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(theme::regular(13.5))
                .color(palette.secondary),
        )
        .wrap(),
    );
}

fn nothing_yet(ui: &mut egui::Ui, palette: &Palette) {
    note(ui, palette, "Aún no hay nada de este tiempo.");
}

/// The time listened, large, how it compares with before, and the counts.
fn figures(ui: &mut egui::Ui, palette: &Palette, span: Span, summary: &Summary) {
    let mut items = vec![
        (length(summary.minutes), "escuchando música"),
        (number(summary.plays.into()), "escuchas"),
        (number(summary.songs.into()), "canciones"),
        (number(summary.artists.into()), "artistas"),
        (number(summary.albums.into()), "álbumes"),
    ];
    if summary.days > 0 {
        items.push((
            length(summary.minutes / summary.days),
            "cada día que escuchas",
        ));
    }
    // Placed by hand: a wrapped row does not wrap columns.
    let room = ui.available_width();
    let mut at = egui::Pos2::ZERO;
    let mut placed = Vec::new();
    for (index, (value, label)) in items.into_iter().enumerate() {
        let (size, color) = if index == 0 {
            (38.0, palette.accent)
        } else {
            (24.0, palette.text)
        };
        let value = ui
            .painter()
            .layout_no_wrap(value, theme::bold(size), color);
        let label = ui.painter().layout_no_wrap(
            label.to_string(),
            theme::regular(13.5),
            palette.secondary,
        );
        let width = value.size().x.max(label.size().x);
        if at.x > 0.0 && at.x + width > room {
            at = pos2(0.0, at.y + 76.0);
        }
        placed.push((at, value, label));
        at.x += width + 34.0;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(room, at.y + 68.0), Sense::hover());
    for (at, value, label) in placed {
        let at = rect.min + at.to_vec2();
        // Every figure stands on the same line, whatever its size.
        let top = pos2(at.x, at.y + 46.0 - value.size().y * 0.92);
        ui.painter().galley(top, value, palette.text);
        ui.painter()
            .galley(pos2(at.x, at.y + 48.0), label, palette.secondary);
    }
    if let Some(before) = summary.before.filter(|before| *before > 0) {
        let change = (f64::from(summary.minutes) / f64::from(before) - 1.0) * 100.0;
        let than = match span {
            Span::Week => "la semana anterior",
            Span::Month => "las 4 semanas anteriores",
            Span::HalfYear => "los 6 meses anteriores",
            _ => "el año anterior",
        };
        let text = if change.abs() < 1.0 {
            format!("Lo mismo que {than}.")
        } else {
            format!(
                "Un {} % {} que {than}.",
                number(change.abs().round() as u64),
                if change > 0.0 { "más" } else { "menos" }
            )
        };
        ui.add_space(8.0);
        theme::text(ui, text, theme::medium(14.0), palette.text);
    }
}

/// A bar chart whose bars say what they are on hover.
fn bars(ui: &mut egui::Ui, palette: &Palette, bars: &[Bar], height: f32) {
    if bars.is_empty() {
        return;
    }
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let most = bars.iter().map(|bar| bar.minutes).max().unwrap_or(0).max(1) as f32;
    // A few years would make bars as wide as the page.
    let step = (rect.width() / bars.len() as f32).min(90.0);
    let floor = rect.bottom() - 22.0;
    let gap = (step * 0.16).clamp(1.0, 6.0);
    let over = response
        .hover_pos()
        .map(|at| ((at.x - rect.left()) / step) as usize)
        .filter(|index| *index < bars.len());
    let painter = ui.painter();
    painter.hline(
        rect.x_range(),
        floor + 0.5,
        egui::Stroke::new(1.0, palette.surface_hover),
    );
    for (index, bar) in bars.iter().enumerate() {
        let left = rect.left() + step * index as f32;
        let tall = (floor - rect.top()) * bar.minutes as f32 / most;
        if bar.minutes > 0 {
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(left + gap / 2.0, floor - tall.max(2.0)),
                    pos2(left + step - gap / 2.0, floor),
                ),
                CornerRadius {
                    nw: 2,
                    ne: 2,
                    sw: 0,
                    se: 0,
                },
                if over == Some(index) {
                    palette.text
                } else {
                    palette.accent
                },
            );
        }
    }
    let label = |x: f32, align, text: &str| {
        painter.text(
            pos2(x, rect.bottom()),
            align,
            text,
            theme::regular(12.5),
            palette.secondary,
        )
    };
    match over {
        Some(index) => {
            let bar = &bars[index];
            let text = format!("{}: {}", bar.label, length(bar.minutes));
            let galley = painter.layout_no_wrap(text, theme::semibold(12.5), palette.text);
            let middle = rect.left() + step * (index as f32 + 0.5);
            let left = (middle - galley.size().x / 2.0)
                .min(rect.right() - galley.size().x)
                .max(rect.left());
            painter.galley(
                pos2(left, rect.bottom() - galley.size().y),
                galley,
                palette.text,
            );
        }
        None => {
            label(rect.left(), Align2::LEFT_BOTTOM, &bars[0].label);
            if bars.len() > 1 {
                let end = (rect.left() + step * bars.len() as f32).max(rect.left() + 260.0);
                label(
                    end.min(rect.right()),
                    Align2::RIGHT_BOTTOM,
                    &bars[bars.len() - 1].label,
                );
            }
        }
    }
}

/// Spotify's genres of the artists it ranks, each artist weighing more the
/// higher it is, as shares of the whole.
fn genres(app: &App, span: Span, summary: &Summary) -> Vec<(String, f32)> {
    if summary.stats_fm {
        let rows = summary.genres.iter();
        return rows.map(|(name, part)| (capital(name), *part)).collect();
    }
    let Some(artists) = app.stats_artists[span.period().index()].get() else {
        return Vec::new();
    };
    let mut sums: HashMap<&str, f32> = HashMap::new();
    for (index, artist) in artists.iter().enumerate() {
        let weight = (artists.len() - index) as f32;
        for genre in &artist.genres {
            *sums.entry(genre).or_default() += weight / artist.genres.len() as f32;
        }
    }
    share(sums.into_iter().map(|(name, sum)| (capital(name), sum)))
}

/// The decades of the songs Spotify ranks.
fn decades(app: &App, span: Span, summary: &Summary) -> Vec<(String, f32)> {
    let named = |decade: u32| {
        if decade < 2000 {
            format!("Los {}", decade % 100)
        } else {
            format!("De {decade} a {}", decade + 9)
        }
    };
    if summary.stats_fm {
        let rows = summary.decades.iter();
        return rows.map(|(decade, part)| (named(*decade), *part)).collect();
    }
    let mut sums: std::collections::BTreeMap<u32, f32> = Default::default();
    for track in tracks(app, span.period().index())
        .get()
        .into_iter()
        .flatten()
    {
        let year = track
            .album
            .as_ref()
            .and_then(|album| album.release_date.as_deref())
            .and_then(|date| date.get(..4))
            .and_then(|year| year.parse::<u32>().ok());
        if let Some(year) = year {
            *sums.entry(year / 10 * 10).or_default() += 1.0;
        }
    }
    let whole: f32 = sums.values().sum();
    sums.into_iter()
        .rev()
        .map(|(decade, sum)| (named(decade), sum / whole))
        .collect()
}

fn share(sums: impl Iterator<Item = (String, f32)>) -> Vec<(String, f32)> {
    let mut rows: Vec<_> = sums.collect();
    let whole: f32 = rows.iter().map(|(_, sum)| sum).sum();
    for row in &mut rows {
        row.1 /= whole.max(f32::EPSILON);
    }
    rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// Rows of a name, a bar and its share.
fn shares(ui: &mut egui::Ui, palette: &Palette, rows: &[(String, f32)]) {
    let most = rows.iter().map(|(_, part)| *part).fold(0.01, f32::max);
    let width = ui.available_width().min(760.0);
    let names = (width * 0.34).clamp(110.0, 220.0);
    for (name, part) in rows {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        let middle = rect.center().y;
        let label = crate::bidi::layout(
            ui.painter(),
            name,
            theme::medium(14.0),
            palette.text,
            names - 12.0,
            1,
            Some(crate::bidi::ELLIPSIS),
        );
        ui.painter().galley(
            pos2(rect.left(), middle - label.size().y / 2.0),
            label,
            palette.text,
        );
        let room = width - names - 56.0;
        let bar = Rect::from_min_size(
            pos2(rect.left() + names, middle - 6.0),
            vec2((room * part / most).max(3.0), 12.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), palette.accent);
        ui.painter().text(
            pos2(bar.right() + 10.0, middle),
            Align2::LEFT_CENTER,
            format!("{} %", ((part * 100.0).round() as u32).max(1)),
            theme::regular(13.0),
            palette.secondary,
        );
    }
}

fn genres_tab(app: &mut App, ui: &mut egui::Ui, span: Span, summary: &Summary) {
    let palette = app.palette;
    if !summary.stats_fm && app.stats_artists[span.period().index()].is_loading() {
        widgets::loading_row(ui, &palette, app.locale);
        return;
    }
    let genres = genres(app, span, summary);
    theme::text(ui, "Géneros", theme::bold(19.0), palette.text);
    ui.add_space(4.0);
    if genres.is_empty() {
        note(
            ui,
            &palette,
            "No sé los géneros de tus artistas de este tiempo.",
        );
    } else {
        note(
            ui,
            &palette,
            if summary.stats_fm {
                FROM_STATS_FM
            } else {
                "Salen de los géneros que Spotify pone a los artistas que más escuchas."
            },
        );
        ui.add_space(10.0);
        shares(ui, &palette, &genres[..genres.len().min(15)]);
    }
    let decades = decades(app, span, summary);
    if !decades.is_empty() {
        ui.add_space(30.0);
        theme::text(ui, "Épocas", theme::bold(19.0), palette.text);
        ui.add_space(4.0);
        note(
            ui,
            &palette,
            if summary.stats_fm {
                "Cuándo salieron tus álbumes más escuchados."
            } else {
                "Cuándo salieron tus canciones más escuchadas."
            },
        );
        ui.add_space(10.0);
        shares(ui, &palette, &decades);
    }
    let known: Vec<(&str, u32)> = if summary.stats_fm {
        let fame = summary.fame.iter();
        fame.map(|(name, fame)| (name.as_str(), *fame)).collect()
    } else {
        app.stats_artists[span.period().index()]
            .get()
            .into_iter()
            .flatten()
            .filter_map(|artist| Some((artist.name.as_str(), artist.popularity?.into())))
            .collect()
    };
    let (Some(most), Some(least)) = (
        known.iter().max_by_key(|(_, fame)| *fame),
        known.iter().min_by_key(|(_, fame)| *fame),
    ) else {
        return;
    };
    let mean = known.iter().map(|(_, fame)| fame).sum::<u32>() / known.len() as u32;
    let taste = match mean {
        0..=34 => "Escuchas a gente que casi nadie conoce.",
        35..=54 => "Tiras a lo poco conocido.",
        55..=74 => "Mezclas lo conocido con lo que no lo es tanto.",
        _ => "Escuchas lo que escucha todo el mundo.",
    };
    let text = format!(
        "{taste} Tus artistas tienen una fama media de {mean} sobre 100. El más famoso es {} y \
         el menos conocido, {}.",
        most.0, least.0
    );
    ui.add_space(30.0);
    theme::text(ui, "Cómo de conocidos son", theme::bold(19.0), palette.text);
    ui.add_space(6.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(theme::regular(15.0))
                .color(palette.text),
        )
        .wrap(),
    );
}

fn habits(ui: &mut egui::Ui, palette: &Palette, summary: &Summary, always: &Always) {
    if summary.plays == 0 {
        nothing_yet(ui, palette);
        return;
    }
    theme::text(ui, "A qué horas", theme::bold(19.0), palette.text);
    ui.add_space(4.0);
    note(ui, palette, &time_of_day(&summary.hours));
    ui.add_space(12.0);
    hours(ui, palette, &summary.hours);
    ui.add_space(30.0);
    theme::text(ui, "Qué días", theme::bold(19.0), palette.text);
    ui.add_space(10.0);
    let whole = summary.weekdays.iter().sum::<u32>().max(1) as f32;
    let days: Vec<(String, f32)> = WEEKDAYS
        .iter()
        .zip(summary.weekdays)
        .map(|(name, minutes)| (capital(name), minutes as f32 / whole))
        .collect();
    shares(ui, palette, &days);
    ui.add_space(30.0);
    theme::text(ui, "El último año", theme::bold(19.0), palette.text);
    ui.add_space(10.0);
    calendar(ui, palette, always);
}

const WEEKDAYS: [&str; 7] = [
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
    "domingo",
];

fn time_of_day(hours: &[u32; 24]) -> String {
    let sum = |range: std::ops::Range<usize>| hours[range].iter().sum::<u32>();
    let parts = [
        (sum(6..12), "por la mañana"),
        (sum(12..20), "por la tarde"),
        (sum(20..24), "por la noche"),
        (sum(0..6), "de madrugada"),
    ];
    let whole = hours.iter().sum::<u32>().max(1);
    let most = parts.iter().max_by_key(|(plays, _)| *plays).unwrap_or(&parts[0]);
    format!(
        "Sobre todo {}: el {} % de lo que escuchas.",
        most.1,
        (most.0 * 100).div_ceil(whole).min(100)
    )
}

fn facts(
    ui: &mut egui::Ui,
    palette: &Palette,
    span: Span,
    summary: &Summary,
    always: &Always,
) {
    let mut lines: Vec<(String, String)> = Vec::new();
    if let Some((day, minutes)) = summary.best_day.filter(|(_, minutes)| *minutes > 0) {
        lines.push((
            "Tu día con más música".into(),
            format!(
                "El {} {}, con {}",
                WEEKDAYS[weekday(day)],
                when(day, always.today),
                length(minutes)
            ),
        ));
    }
    if let Some((row, day, plays)) = &summary.on_repeat {
        lines.push((
            "En bucle".into(),
            format!(
                "{} de {}: {plays} veces el {}",
                row.name,
                row.detail,
                when(*day, always.today)
            ),
        ));
    }
    if let Some(first) = summary
        .top_artists
        .first()
        .filter(|first| summary.plays > 0 && first.plays > 0)
    {
        lines.push((
            "El que más suena".into(),
            format!(
                "{} es el {} % de lo que escuchas",
                first.name,
                (first.plays * 100 / summary.plays).max(1)
            ),
        ));
    }
    if summary.found_count > 0 {
        let some = summary.found.first().map(|row| row.name.as_str());
        lines.push((
            "Artistas nuevos".into(),
            match (summary.found_count, some) {
                (1, Some(name)) => format!("Uno: {name}"),
                (count, Some(name)) => format!("{count}, y el que más, {name}"),
                (count, None) => count.to_string(),
            },
        ));
    }
    if always.best_streak > 1 {
        lines.push((
            "Días seguidos con música".into(),
            if always.streak == always.best_streak {
                format!("{}, y es tu récord", always.streak)
            } else {
                format!("{} ahora; tu récord son {}", always.streak, always.best_streak)
            },
        ));
    }
    if span == Span::All
        && let Some((row, at)) = &always.first
    {
        lines.push((
            "Lo primero que tengo apuntado".into(),
            format!(
                "{} de {}, el {}",
                row.name,
                row.detail,
                long_day_name(local_day(*at))
            ),
        ));
    }
    let names = (ui.available_width() * 0.4).clamp(130.0, 250.0);
    for (name, value) in lines {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui(vec2(names, 0.0), |ui| {
                ui.set_width(names);
                note(ui, palette, &name);
            });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(value)
                        .font(theme::medium(14.5))
                        .color(palette.text),
                )
                .wrap(),
            );
        });
        ui.add_space(9.0);
    }
}

fn when(day: i64, today: i64) -> String {
    if today - day > 300 {
        long_day_name(day)
    } else {
        day_name(day)
    }
}

/// A square a day, a column a week, darker the more music there was.
fn calendar(ui: &mut egui::Ui, palette: &Palette, always: &Always) {
    let weeks = always.calendar.len().div_ceil(7);
    let left = 30.0;
    let step = ((ui.available_width() - left) / weeks as f32).clamp(8.0, 17.0);
    // On a narrow window the oldest weeks are left out.
    let fit = (((ui.available_width() - left) / step) as usize).min(weeks);
    let skip = weeks - fit;
    let (rect, response) = ui.allocate_exact_size(
        vec2(left + step * fit as f32, step * 7.0 + 26.0),
        Sense::hover(),
    );
    let most = always.calendar.iter().copied().max().unwrap_or(0).max(1) as f32;
    let start = always.today - always.calendar.len() as i64 + 1;
    let over = response.hover_pos().and_then(|at| {
        let (x, y) = ((at.x - rect.left() - left) / step, (at.y - rect.top()) / step);
        (x >= 0.0 && (0.0..7.0).contains(&y)).then_some(((x as usize) + skip) * 7 + y as usize)
    });
    let painter = ui.painter();
    for (index, minutes) in always.calendar.iter().enumerate().skip(skip * 7) {
        let at = pos2(
            rect.left() + left + step * (index / 7 - skip) as f32,
            rect.top() + step * (index % 7) as f32,
        );
        let color = if *minutes == 0 {
            palette.surface
        } else {
            // The root keeps ordinary days apart from none at all.
            let part = 0.25 + 0.75 * (*minutes as f32 / most).sqrt();
            palette.surface.lerp_to_gamma(palette.accent, part)
        };
        let square = Rect::from_min_size(at, vec2(step - 2.0, step - 2.0));
        painter.rect_filled(square, CornerRadius::same(2), color);
        if over == Some(index) {
            painter.rect_stroke(
                square,
                CornerRadius::same(2),
                egui::Stroke::new(1.5, palette.text),
                egui::StrokeKind::Outside,
            );
        }
    }
    for (row, name) in [(0, "lu"), (2, "mi"), (4, "vi")] {
        painter.text(
            pos2(rect.left(), rect.top() + step * (row as f32 + 0.5) - 1.0),
            Align2::LEFT_CENTER,
            name,
            theme::regular(12.0),
            palette.secondary,
        );
    }
    let text = over
        .and_then(|index| Some((index, always.calendar.get(index)?)))
        .map(|(index, minutes)| {
            let day = start + index as i64;
            let much = if *minutes == 0 {
                "nada".to_string()
            } else {
                length(*minutes)
            };
            format!("{} {}: {much}", capital(WEEKDAYS[weekday(day)]), day_name(day))
        })
        .unwrap_or_else(|| "Cada cuadro es un día. Cuanto más color, más música.".to_string());
    painter.text(
        pos2(rect.left() + left, rect.bottom()),
        Align2::LEFT_BOTTOM,
        text,
        theme::regular(12.5),
        palette.secondary,
    );
}

/// Where the figures come from, and how to bring in the years before.
fn sources(app: &mut App, ui: &mut egui::Ui, span: Span) {
    let palette = app.palette;
    ui.separator();
    ui.add_space(14.0);
    theme::text(ui, "De dónde salen los números", theme::bold(16.0), palette.text);
    ui.add_space(4.0);
    if let Some(account) = app.stats.fm.account().cloned() {
        note(
            ui,
            &palette,
            &format!(
                "De tu perfil de stats.fm, {}. Se vuelven a mirar cada media hora mientras tengas \
                 esta página abierta.",
                account.name
            ),
        );
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            if app.stats.fm.is_reading(span) {
                theme::spinner(ui, 18.0, palette.secondary);
            } else if theme::soft_button(ui, &palette, None, "Mirar otra vez", false).clicked() {
                app.stats.fm.refresh();
            }
            if theme::soft_button(ui, &palette, Some(Icon::ExternalLink), "Abrir stats.fm", false)
                .clicked()
                && let Ok(mut address) = reqwest::Url::parse("https://stats.fm")
            {
                if let Ok(mut parts) = address.path_segments_mut() {
                    parts.push(&account.id);
                }
                app.actions.push(Action::OpenUrl(address.to_string()));
            }
            if theme::soft_button(ui, &palette, None, "Dejar de usar stats.fm", false).clicked() {
                app.stats.fm.disconnect();
            }
        });
        return;
    }
    if !app.stats.fm.is_offered() {
        note(ui, &palette, "También pueden salir de tu cuenta de stats.fm:");
        ui.add_space(8.0);
        stats_fm_form(app, ui, false);
        ui.add_space(18.0);
    }
    let since = app
        .stats
        .first()
        .map(|first| long_day_name(local_day(first)));
    if app.stats.has_import() {
        note(
            ui,
            &palette,
            &format!(
                "Tienes traído tu historial de Spotify: {} escuchas desde el {}. Lo de después lo \
                 cuento yo. Todo se queda en este ordenador.",
                number(app.stats.len() as u64),
                since.unwrap_or_default()
            ),
        );
    } else {
        let mut text = match since {
            Some(since) => format!("Cuento desde el {since}"),
            None => "Cuento desde que lo instalaste".to_string(),
        };
        text.push_str(
            ", lo que pongas aquí y lo último que hayas puesto en el móvil. Las listas «según \
             Spotify» sí conocen lo de antes.",
        );
        if span == Span::All {
            text.push_str(" Para ver de verdad «siempre», trae tu historial.");
        }
        note(ui, &palette, &text);
        ui.add_space(12.0);
        note(
            ui,
            &palette,
            "Para tener todos tus años: pide a Spotify tu «historial de reproducción ampliado». \
             Llega un .zip por correo en unos días (pueden ser hasta 30). Luego elígelo aquí, sin \
             descomprimir.",
        );
    }
    ui.add_space(12.0);
    if app.stats.is_reading() {
        ui.horizontal(|ui| {
            theme::spinner(ui, 18.0, palette.secondary);
            note(ui, &palette, "Leyendo tu historial…");
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            if !app.stats.has_import()
                && theme::soft_button(
                    ui,
                    &palette,
                    Some(Icon::ExternalLink),
                    "Pedirlo a Spotify",
                    false,
                )
                .clicked()
            {
                app.actions.push(Action::OpenUrl(
                    "https://www.spotify.com/account/privacy/".to_string(),
                ));
            }
            let label = if app.stats.has_import() {
                "Traer uno más nuevo"
            } else {
                "Ya tengo el .zip"
            };
            if theme::soft_button(ui, &palette, None, label, false).clicked() {
                let ctx = ui.ctx().clone();
                app.stats.choose_import(&ctx);
            }
        });
    }
    if let Some(error) = &app.stats.import_error {
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(error)
                    .font(theme::medium(14.0))
                    .color(palette.text),
            )
            .wrap(),
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    Songs,
    Artists,
    Albums,
}

fn ranking(app: &mut App, ui: &mut egui::Ui, rows: &[Row], of: Of, count: usize) {
    let palette = app.palette;
    ui.spacing_mut().item_spacing.y = 0.0;
    let most = rows.iter().map(|row| row.plays).max().unwrap_or(1).max(1) as f32;
    for (index, row) in rows.iter().take(count).enumerate() {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
        if ui.is_rect_visible(rect) {
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), palette.surface_hover);
            }
            let middle = rect.center().y;
            ui.painter().text(
                pos2(rect.left() + 18.0, middle),
                Align2::CENTER_CENTER,
                (index + 1).to_string(),
                theme::bold(if index < 99 { 16.0 } else { 13.0 }),
                if index == 0 {
                    palette.accent
                } else {
                    palette.secondary
                },
            );
            let art = Rect::from_center_size(pos2(rect.left() + 62.0, middle), vec2(48.0, 48.0));
            widgets::paint_cover(
                ui,
                &palette,
                row.image.as_deref(),
                art,
                if of == Of::Artists { 24.0 } else { 4.0 },
                match of {
                    Of::Songs => Icon::Music,
                    Of::Artists => Icon::User,
                    Of::Albums => Icon::Disc,
                },
                Some(app.backend.art()),
            );
            let left = art.right() + 14.0;
            let mut right = rect.right() - 12.0;
            // Spotify ranks, but does not say how many times.
            if row.plays > 0 {
                let plays = ui.painter().text(
                    pos2(right, middle - 9.0),
                    Align2::RIGHT_CENTER,
                    times(row.plays),
                    theme::semibold(13.5),
                    palette.text,
                );
                let spent = ui.painter().text(
                    pos2(right, middle + 10.0),
                    Align2::RIGHT_CENTER,
                    length(row.minutes),
                    theme::regular(12.5),
                    palette.secondary,
                );
                right = plays.left().min(spent.left()) - 14.0;
                // How far it is from the first.
                let room = right - left;
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        pos2(left, rect.bottom() - 7.0),
                        vec2((room * row.plays as f32 / most).max(2.0), 3.0),
                    ),
                    CornerRadius::same(1),
                    palette.accent.gamma_multiply(0.55),
                );
            }
            let line = |ui: &egui::Ui, text: &str, font, color| {
                crate::bidi::layout(
                    ui.painter(),
                    text,
                    font,
                    color,
                    (right - left).max(20.0),
                    1,
                    Some(crate::bidi::ELLIPSIS),
                )
            };
            let name = line(ui, &row.name, theme::semibold(15.0), palette.text);
            if row.detail.is_empty() {
                let top = middle - name.size().y / 2.0;
                ui.painter().galley(pos2(left, top), name, palette.text);
            } else {
                let detail = line(ui, &row.detail, theme::regular(13.0), palette.secondary);
                ui.painter()
                    .galley(pos2(left, rect.top() + 9.0), name, palette.text);
                ui.painter()
                    .galley(pos2(left, rect.top() + 30.0), detail, palette.secondary);
            }
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("{}. {} {} {}", index + 1, row.name, row.detail, times(row.plays)),
            )
        });
        theme::focus_ring(ui, &response);
        if let Some(target) = &row.target {
            let response = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(match of {
                    Of::Songs => "Reproducir",
                    Of::Artists => "Ver artista",
                    Of::Albums => "Ver álbum",
                });
            if response.clicked() {
                app.actions.push(match of {
                    Of::Songs => Action::PlayUris {
                        uris: vec![target.clone()],
                        index: 0,
                    },
                    Of::Artists => Action::Open(Page::Artist(target.clone())),
                    Of::Albums => Action::Open(Page::Album(target.clone())),
                });
            }
        }
    }
}

fn hours(ui: &mut egui::Ui, palette: &Palette, hours: &[u32; 24]) {
    let width = ui.available_width().min(760.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 120.0), Sense::hover());
    let most = hours.iter().copied().max().unwrap_or(1).max(1) as f32;
    let step = rect.width() / 24.0;
    let floor = rect.bottom() - 22.0;
    let over = response
        .hover_pos()
        .map(|at| ((at.x - rect.left()) / step) as usize);
    for (hour, plays) in hours.iter().enumerate() {
        let left = rect.left() + step * hour as f32;
        let height = (floor - rect.top()) * *plays as f32 / most;
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(left + 2.0, floor - height.max(2.0)),
                pos2(left + step - 2.0, floor),
            ),
            CornerRadius::same(2),
            if over == Some(hour) {
                palette.text
            } else if *plays > 0 {
                palette.accent
            } else {
                palette.surface_hover
            },
        );
        if over.is_none() && hour % 6 == 0 {
            ui.painter().text(
                pos2(left + 2.0, rect.bottom()),
                Align2::LEFT_BOTTOM,
                format!("{hour}:00"),
                theme::regular(12.5),
                palette.secondary,
            );
        }
    }
    if let Some(hour) = over.filter(|hour| *hour < 24) {
        let plays = match hours[hour] {
            0 => "nada".to_string(),
            1 => "1 canción".to_string(),
            plays => format!("{plays} canciones"),
        };
        ui.painter().text(
            pos2(rect.left() + 2.0, rect.bottom()),
            Align2::LEFT_BOTTOM,
            format!("De {hour}:00 a {}:00: {plays}", (hour + 1) % 24),
            theme::semibold(12.5),
            palette.text,
        );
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
