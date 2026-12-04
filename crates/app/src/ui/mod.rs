pub mod analysis;
pub mod dictionary;
pub mod library;
pub mod theme;

use chordai_core::analysis::ChordComplexity;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};

use crate::app::{ChordaiApp, Screen};
use crate::update::Status;
use theme::Icon;

/// Seconds the home page takes to trade its lockup for the search results.
const SEARCH_MORPH: f32 = 0.34;

/// Progress of the home page's shift from the big lockup to the search
/// results, from 0 to 1. The page and the app bar both read it, so the brand
/// change is one movement instead of two unrelated swaps.
pub(crate) fn search_morph(ui: &egui::Ui, searching: bool) -> f32 {
    let duration = if ui.style().animation_time > 0.0 {
        SEARCH_MORPH
    } else {
        0.0
    };
    ui.ctx().animate_bool_with_time_and_easing(
        egui::Id::unique("song_search_morph"),
        searching,
        duration,
        ease_in_out,
    )
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

pub fn app_bar(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    if app.screen == Screen::Library {
        // The idle page carries its own, larger lockup in the middle of the
        // page; the bar's compact brand only eases in as the results take
        // over, so nothing appears on a single frame.
        let t = search_morph(ui, !app.song_query.trim().is_empty());
        if t <= 0.001 {
            return;
        }
        theme::centered_row(ui, |ui| {
            ui.scope(|ui| {
                ui.multiply_opacity(t);
                theme::brand(ui, 28.0, 16.0);
            });
        });
        return;
    }
    theme::centered_row(ui, |ui| match app.screen {
        Screen::Analysis => song_bar(app, ui),
        _ => tab_bar(app, ui),
    });
}

fn tab_bar(_app: &mut ChordaiApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        theme::brand(ui, 28.0, 16.0);
    });
}

fn song_bar(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let entry = app
        .selected_id
        .as_ref()
        .and_then(|id| app.library.as_ref().and_then(|library| library.entry(id)))
        .map(|entry| (entry.title.clone(), source_label(&entry.origin)));
    let (title, origin) = entry.unwrap_or_else(|| ("Song".to_string(), String::new()));

    ui.horizontal(|ui| {
        if theme::icon_button(ui, Icon::Back, theme::INK).clicked() {
            app.go_back();
        }
        ui.add_space(2.0);
        // Re-analyse lives with the progression below, so the title gets the
        // whole header to itself and a long name has room to scroll.
        let title_width = ui.available_width().max(80.0);
        ui.vertical(|ui| {
            ui.set_max_width(title_width);
            ui.spacing_mut().item_spacing.y = 0.0;
            song_title(ui, &title, title_width);
            if !origin.is_empty() {
                ui.label(
                    RichText::new(origin)
                        .font(theme::regular(11.0))
                        .color(theme::MUTED),
                );
            }
        });
    });
}

/// The song title in the header. A title that fits is simply drawn; a longer
/// one scrolls steadily from right to left and repeats without end, so the
/// whole name is readable without truncating or reversing direction.
fn song_title(ui: &mut egui::Ui, title: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 19.0), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    let galley = painter.layout_no_wrap(title.to_owned(), theme::medium(15.0), theme::INK);
    let height = rect.center().y - galley.size().y * 0.5;
    let overflow = galley.size().x - rect.width();
    if overflow <= 0.5 {
        painter.galley(Pos2::new(rect.left(), height), galley, theme::INK);
        return;
    }
    // A gap keeps the end of one pass from running into the start of the next.
    const GAP: f32 = 56.0;
    const SPEED: f32 = 26.0;
    let cycle = galley.size().x + GAP;
    let elapsed = ui.input(|input| input.time) as f32;
    let shift = (elapsed * SPEED) % cycle;
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));
    // Draw two copies so the loop is seamless: the second one is already
    // entering as the first leaves.
    painter.galley(
        Pos2::new(rect.left() - shift, height),
        galley.clone(),
        theme::INK,
    );
    painter.galley(
        Pos2::new(rect.left() - shift + cycle, height),
        galley,
        theme::INK,
    );
}

pub fn bottom_nav(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    theme::centered_row(ui, |ui| {
        let width = ui.available_width();
        ui.spacing_mut().item_spacing.x = 0.0;
        for (screen, icon, label) in [
            (Screen::Library, Icon::Waveform, "Songs"),
            (Screen::Dictionary, Icon::Grid, "Chords"),
            (Screen::About, Icon::Sliders, "Settings"),
        ] {
            let response = nav_item(ui, icon, label, app.screen == screen, width / 3.0);
            if response.clicked() {
                app.screen = screen;
                app.confirm_delete = None;
            }
        }
    });
}

fn nav_item(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    active: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, theme::NAV_HEIGHT), Sense::click());
    let color = if active { theme::CREAM } else { theme::MUTED };
    let painter = ui.painter();
    let icon_center = Pos2::new(rect.center().x, rect.top() + 19.0);
    if active {
        painter.rect_filled(
            Rect::from_center_size(icon_center, Vec2::new(42.0, 27.0)),
            CornerRadius::same(14),
            theme::SURFACE_2,
        );
    }
    theme::draw_icon(
        painter,
        icon,
        Rect::from_center_size(icon_center, Vec2::splat(22.0)),
        color,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 45.0),
        Align2::CENTER_CENTER,
        label,
        theme::medium(10.5),
        color,
    );
    response
}

fn source_label(origin: &str) -> String {
    match origin {
        "local" => "From this device".to_string(),
        "inbox" => "Imported".to_string(),
        other => other.to_string(),
    }
}

/// A small floating update pill centred above the navigation, or above the
/// bottom of the song screen. It starts minimized and shows only the version
/// and the one action that matters; tapping the label opens the release notes.
/// The minimized pill keeps one width for every status, so it does not jump
/// about as the text and the progress change.
pub(crate) fn update_popup(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    if !app.updater.should_show() {
        return;
    }
    let status = app.updater.status().clone();
    let mut install = false;
    let mut resume = false;
    let mut toggle = false;

    let nav = matches!(
        app.screen,
        Screen::Library | Screen::Dictionary | Screen::About
    );
    let bottom = app.insets.bottom + if nav { theme::NAV_HEIGHT } else { 0.0 } + 14.0;
    let available = ui.ctx().content_rect().width() - app.insets.left - app.insets.right;
    let max_width = (available - 32.0).clamp(180.0, 320.0);
    let expanded = app.updater.is_expanded();
    let content_width = max_width.min(300.0);

    egui::Area::new(egui::Id::unique("update_popup"))
        .order(egui::Order::Foreground)
        .movable(false)
        .fade_in(false)
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -bottom))
        .show(ui.ctx(), |ui| {
            // Measure the widest label and action the pill can ever show, so
            // one fixed width holds both the longest version text and the
            // Install chip without clipping either.
            let widest_label = ["Update 0.0.0", "Update paused"]
                .into_iter()
                .map(|text| {
                    ui.painter()
                        .layout_no_wrap(text.to_owned(), theme::semibold(12.5), theme::INK)
                        .size()
                        .x
                })
                .fold(0.0, f32::max);
            let widest_action = ui
                .painter()
                .layout_no_wrap("Install".to_owned(), theme::semibold(12.0), theme::NAVY)
                .size()
                .x
                + 22.0;
            let glyph = 20.0;
            let gap = 7.0;
            let margins = 24.0;
            // A couple of pixels of slack cover the difference between a
            // measured galley and the one the row actually lays out.
            let slack = 6.0;
            let pill_width = glyph + gap + widest_label + gap + widest_action + margins + slack;
            ui.set_max_width(max_width.max(pill_width));
            egui::Frame::default()
                .fill(theme::SURFACE_2)
                .corner_radius(CornerRadius::same(if expanded { 16 } else { 22 }))
                .stroke(Stroke::new(1.0, theme::LINE))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(110),
                })
                .inner_margin(if expanded {
                    egui::Margin::symmetric(14, 9)
                } else {
                    egui::Margin::symmetric(12, 5)
                })
                .show(ui, |ui| {
                    if expanded {
                        ui.set_width(content_width - 28.0);
                    } else {
                        ui.set_width(pill_width - margins);
                    }
                    // The pill row stays in both states, so tapping the label
                    // always opens or closes the notes and the action is never
                    // lost.
                    ui.spacing_mut().interact_size.y = 26.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let mut tapped = status_glyph(ui, &status).clicked();
                        let label = match &status {
                            Status::Downloading { version, .. } | Status::Ready { version } => {
                                format!("Update {version}")
                            }
                            Status::Failed { .. } => "Update paused".to_string(),
                            _ => "Update".to_string(),
                        };
                        tapped |= ui
                            .label(
                                RichText::new(label)
                                    .font(theme::semibold(12.5))
                                    .color(theme::INK),
                            )
                            .interact(Sense::click())
                            .clicked();
                        if tapped {
                            toggle = true;
                        }
                        // The readout ends the fixed row instead of widening
                        // it, so the pill stays put as the status changes.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match &status {
                                Status::Downloading {
                                    received, total, ..
                                } => {
                                    if let Some(total) = total.filter(|total| *total > 0) {
                                        let percent = (*received as f64 / total as f64 * 100.0)
                                            .clamp(0.0, 100.0)
                                            as u32;
                                        ui.label(
                                            RichText::new(format!("{percent}%"))
                                                .font(theme::medium(11.0))
                                                .color(theme::MUTED),
                                        );
                                    }
                                }
                                Status::Ready { .. } => {
                                    if pill_action(ui, "Install").clicked() {
                                        install = true;
                                    }
                                }
                                Status::Failed { .. } => {
                                    if pill_action(ui, "Resume").clicked() {
                                        resume = true;
                                    }
                                }
                                _ => {}
                            }
                        });
                    });

                    if expanded {
                        details(app, ui, &status);
                    }
                });
        });

    if toggle {
        app.updater.toggle_expanded();
    }
    if resume {
        app.updater.retry();
    }
    if install {
        app.install_update();
    }
}

/// The one action inside the pill: a cream lozenge small enough to sit on the
/// same line as the version.
fn pill_action(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::semibold(12.0), theme::NAVY);
    let width = galley.size().x + 22.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.is_pointer_button_down_on() {
        theme::CREAM.gamma_multiply(0.85)
    } else if response.hovered() {
        theme::CREAM.gamma_multiply(0.93)
    } else {
        theme::CREAM
    };
    ui.painter().rect_filled(rect, CornerRadius::same(13), fill);
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, theme::NAVY);
    response
}

/// Notes under the pill, shown only when the card is expanded. Short by
/// design: a couple of lines and no repeated version or size readouts.
fn details(app: &ChordaiApp, ui: &mut egui::Ui, status: &Status) {
    ui.spacing_mut().interact_size.y = 18.0;
    ui.spacing_mut().item_spacing.y = 5.0;
    ui.add_space(6.0);

    let notes = app.updater.notes();
    if !notes.is_empty() {
        ui.label(
            RichText::new(notes)
                .font(theme::regular(12.0))
                .color(theme::CREAM_DIM)
                .line_height(Some(17.0)),
        );
    }

    if let Status::Failed { message } = status {
        ui.label(
            RichText::new(message)
                .font(theme::regular(12.0))
                .color(theme::DANGER)
                .line_height(Some(17.0)),
        );
    }
    if matches!(status, Status::Downloading { .. }) {
        ui.add_space(4.0);
        progress_bar(ui, app.updater.received(), app.updater.total(), false);
    }
}

fn status_glyph(ui: &mut egui::Ui, status: &Status) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    match status {
        Status::Ready { .. } => {
            painter.circle_filled(rect.center(), 10.0, theme::CREAM);
            theme::draw_icon(painter, Icon::Check, rect.shrink(6.0), theme::NAVY);
        }
        Status::Failed { .. } => {
            painter.circle_filled(rect.center(), 10.0, theme::SURFACE_3);
            theme::draw_icon(painter, Icon::Download, rect.shrink(6.0), theme::DANGER);
        }
        _ => {
            painter.circle_filled(rect.center(), 10.0, theme::SURFACE_3);
            theme::draw_icon(painter, Icon::Download, rect.shrink(6.0), theme::CREAM);
        }
    }
    response
}

fn progress_bar(ui: &mut egui::Ui, received: u64, total: Option<u64>, complete: bool) {
    ui.add_space(6.0);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 3.0), Sense::hover());
    let fraction = if complete {
        1.0
    } else {
        total.filter(|total| *total > 0).map_or(0.0, |total| {
            (received as f32 / total as f32).clamp(0.0, 1.0)
        })
    };
    let radius = CornerRadius::same(2);
    ui.painter().rect_filled(rect, radius, theme::SURFACE_3);
    if fraction > 0.0 {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(width * fraction, 3.0)),
            radius,
            theme::CREAM,
        );
    }
}

pub fn about(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let count = app
        .library
        .as_ref()
        .map(|library| library.entries().len())
        .unwrap_or(0);
    let storage = app.root.display().to_string();

    ui.add_space(8.0);
    theme::title(ui, "Settings");
    ui.add_space(18.0);

    theme::card(ui, |ui| {
        theme::section(ui, "Library");
        ui.add_space(6.0);
        info_row(ui, "Songs", count.to_string());
        ui.add_space(8.0);
        ui.label(
            RichText::new("Storage")
                .font(theme::medium(11.5))
                .color(theme::MUTED),
        );
        ui.add(
            egui::Label::new(
                RichText::new(storage)
                    .font(theme::regular(11.5))
                    .color(theme::INK),
            )
            .wrap(),
        );
        ui.add_space(12.0);
        if theme::secondary_button(ui, "Rescan import inbox", ui.available_width()).clicked() {
            app.scan_inbox();
        }
    });

    ui.add_space(14.0);
    theme::card(ui, |ui| {
        theme::section(ui, "Analysis");
        ui.add_space(6.0);
        theme::body(
            ui,
            "Chords, key and tempo come from deterministic signal processing: a chromagram, \
             chord templates and a key profile. No audio is uploaded and no model file is used.",
        );
        ui.add_space(10.0);
        bullet(ui, true, "Chords, key and tempo");
        bullet(ui, true, "Chord diagrams and a searchable dictionary");
        bullet(ui, true, "Audio files and links, kept in a local library");
    });

    ui.add_space(14.0);
    theme::card(ui, |ui| {
        theme::section(ui, "Chord detail");
        ui.add_space(6.0);
        theme::body(
            ui,
            "Basic uses the original app's short list: major and minor triads, sevenths, \
             diminished, augmented, suspended and half-diminished. Precise also labels \
             sus2 and sixth chords. Changing this re-analyses the open song immediately.",
        );
        ui.add_space(10.0);
        let selected = usize::from(app.complexity == ChordComplexity::Precise);
        if let Some(index) = theme::switch(
            ui,
            "about_detail",
            ["Basic", "Precise"],
            selected,
            ui.available_width(),
        ) {
            app.set_complexity(if index == 0 {
                ChordComplexity::Basic
            } else {
                ChordComplexity::Precise
            });
        }
    });

    ui.add_space(14.0);
    theme::card(ui, |ui| {
        theme::section(ui, "Not in this build");
        ui.add_space(4.0);
        theme::body(
            ui,
            "The original app adds these with on-device models. This rewrite keeps the parts \
             that can be rebuilt from plain DSP.",
        );
        ui.add_space(10.0);
        bullet(ui, false, "Microphone and live recognition");
        bullet(ui, false, "Lyrics and karaoke alignment");
        bullet(ui, false, "Stem separation");
        bullet(ui, false, "MIDI export");
    });

    ui.add_space(14.0);
    theme::card(ui, |ui| {
        theme::section(ui, "About this build");
        ui.add_space(6.0);
        info_row(
            ui,
            "Version",
            format!("{} · Rust + egui", env!("CARGO_PKG_VERSION")),
        );
        ui.add_space(8.0);
        theme::body(
            ui,
            "Chording is a recreation of Chord ai for Android, made to study how the app works. \
             Not affiliated with Machinita Technologies.",
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new("Figtree is bundled under the SIL Open Font License.")
                .font(theme::regular(11.5))
                .color(theme::MUTED),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("github.com/minatolun-dotcom/Chording")
                .font(theme::regular(11.5))
                .color(theme::CREAM_DIM),
        );
    });
}

fn info_row(ui: &mut egui::Ui, label: &str, value: String) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(theme::regular(13.0))
                .color(theme::MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .font(theme::medium(13.0))
                    .color(theme::INK),
            );
        });
    });
}

fn bullet(ui: &mut egui::Ui, included: bool, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        theme::draw_icon(
            ui.painter(),
            if included { Icon::Check } else { Icon::Minus },
            rect,
            if included { theme::CREAM } else { theme::MUTED },
        );
        ui.label(
            RichText::new(text)
                .font(theme::regular(13.5))
                .color(if included { theme::INK } else { theme::MUTED }),
        );
    });
}

/// The chord diagram used in empty states and the dictionary header.
pub fn chord_sketch(ui: &mut egui::Ui, height: f32) {
    let width = ui.available_width().min(220.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let board = Rect::from_center_size(rect.center(), Vec2::new(width * 0.7, height * 0.66));
    let line = Stroke::new(1.0, theme::MUTED.gamma_multiply(0.55));
    for string in 0..6 {
        let x = board.left() + board.width() * string as f32 / 5.0;
        painter.line_segment(
            [Pos2::new(x, board.top()), Pos2::new(x, board.bottom())],
            line,
        );
    }
    for fret in 0..=4 {
        let y = board.top() + board.height() * fret as f32 / 4.0;
        painter.line_segment(
            [Pos2::new(board.left(), y), Pos2::new(board.right(), y)],
            line,
        );
    }
    painter.rect_stroke(
        Rect::from_min_max(
            Pos2::new(board.left() - 10.0, board.top() - 10.0),
            Pos2::new(board.right() + 10.0, board.bottom() + 10.0),
        ),
        CornerRadius::same(16),
        Stroke::new(1.0, theme::LINE),
        StrokeKind::Outside,
    );
    for (string, fret) in [(1, 1), (3, 2), (4, 0)] {
        let x = board.left() + board.width() * string as f32 / 5.0;
        if fret == 0 {
            painter.circle_stroke(
                Pos2::new(x, board.top() - 16.0),
                4.0,
                Stroke::new(1.2, theme::CREAM),
            );
        } else {
            let y = board.top() + board.height() * (fret as f32 - 0.5) / 4.0;
            painter.circle_filled(Pos2::new(x, y), 7.0, theme::CREAM);
        }
    }
    painter.text(
        Pos2::new(rect.center().x, board.bottom() + 26.0),
        Align2::CENTER_CENTER,
        "C",
        theme::light(20.0),
        theme::CREAM,
    );
}

#[allow(dead_code)]
fn color_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}
