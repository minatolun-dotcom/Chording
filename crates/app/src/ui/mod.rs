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

pub fn app_bar(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    theme::centered_row(ui, |ui| match app.screen {
        Screen::Analysis => song_bar(app, ui),
        _ => tab_bar(app, ui),
    });
}

fn tab_bar(_app: &mut ChordaiApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        theme::mark(ui, 28.0);
        ui.label(
            RichText::new("Chording")
                .font(theme::medium(16.0))
                .color(theme::CREAM),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new("on-device")
                    .font(theme::regular(11.0))
                    .color(theme::MUTED.gamma_multiply(0.8)),
            );
        });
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
        let bar_width = ui.available_width();
        ui.vertical(|ui| {
            ui.set_max_width((bar_width - 130.0).max(80.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .font(theme::medium(15.0))
                        .color(theme::INK),
                )
                .truncate(),
            );
            if !origin.is_empty() {
                ui.label(
                    RichText::new(origin)
                        .font(theme::regular(11.0))
                        .color(theme::MUTED),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if app.is_busy() {
                ui.spinner();
            } else if app.analysis.is_some()
                && theme::quiet_button(ui, "Re-analyse", theme::CREAM).clicked()
            {
                app.reanalyse();
            }
        });
    });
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

/// A compact floating update card above the navigation, or above the bottom
/// of the song screen. It starts minimized on every launch: the row shows just
/// the version, progress and the one action that matters, and tapping it opens
/// the release notes and details without leaving the page.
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
    let bottom = app.insets.bottom + if nav { theme::NAV_HEIGHT } else { 0.0 } + 12.0;
    let right = app.insets.right + 14.0;
    let width = (ui.ctx().content_rect().width() - right - 16.0).clamp(230.0, 280.0);

    egui::Area::new(egui::Id::unique("update_popup"))
        .order(egui::Order::Foreground)
        .movable(false)
        .fade_in(false)
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-right, -bottom))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            egui::Frame::default()
                .fill(theme::SURFACE_2)
                .corner_radius(CornerRadius::same(16))
                .stroke(Stroke::new(1.0, theme::LINE))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(110),
                })
                .inner_margin(egui::Margin::symmetric(13, 8))
                .show(ui, |ui| {
                    ui.set_width(width - 26.0);
                    // The compact row is a status line, not a form: do not let
                    // the 44 pt touch minimum inflate the whole card.
                    ui.spacing_mut().interact_size.y = 32.0;
                    let (title, subtitle) = match &status {
                        Status::Downloading {
                            version,
                            received,
                            total,
                        } => (
                            format!("Update {version}"),
                            download_detail(*received, *total),
                        ),
                        Status::Ready { version } => (
                            format!("Update {version} ready"),
                            app.updater
                                .notice()
                                .unwrap_or("Tap Install to update.")
                                .to_string(),
                        ),
                        Status::Failed { .. } => (
                            "Update paused".to_string(),
                            "Tap Resume to continue.".to_string(),
                        ),
                        _ => ("Update".to_string(), String::new()),
                    };

                    ui.horizontal(|ui| {
                        status_glyph(ui, &status);
                        let text = ui
                            .vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.set_max_width((width - 138.0).max(90.0));
                                ui.label(
                                    RichText::new(title)
                                        .font(theme::semibold(13.0))
                                        .color(theme::INK),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.label(
                                    RichText::new(subtitle)
                                        .font(theme::regular(11.0))
                                        .color(theme::MUTED),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            })
                            .response
                            .interact(Sense::click());
                        if text.clicked() {
                            toggle = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if chevron_button(ui, app.updater.is_expanded()).clicked() {
                                toggle = true;
                            }
                            match &status {
                                Status::Ready { .. } if !app.updater.is_expanded() => {
                                    if theme::chip(ui, "Install", true).clicked() {
                                        install = true;
                                    }
                                }
                                Status::Failed { .. } => {
                                    if theme::chip(ui, "Resume", false).clicked() {
                                        resume = true;
                                    }
                                }
                                _ => {}
                            }
                        });
                    });

                    if app.updater.is_expanded() {
                        let (detail_install, detail_resume) = details(app, ui, &status, width);
                        install |= detail_install;
                        resume |= detail_resume;
                    } else {
                        progress_bar(
                            ui,
                            app.updater.received(),
                            app.updater.total(),
                            matches!(&status, Status::Ready { .. }),
                        );
                    }
                });
            // The card paints a few points past the area's measured content
            // (its frame/shadow); reserve that strip so the whole visible card
            // is inside the layer that receives taps.
            ui.add_space(12.0);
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

/// Expanded update details. Returns the actions the user asked for, so the
/// caller can keep the popup's own borrow short and apply them after the area.
fn details(app: &ChordaiApp, ui: &mut egui::Ui, status: &Status, width: f32) -> (bool, bool) {
    let mut install = false;
    let mut resume = false;
    // Information rows are text, not controls: keep them short so the card
    // stays compact instead of inheriting the 44 pt touch minimum.
    ui.spacing_mut().interact_size.y = 18.0;
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.add_space(8.0);
    let top = ui.cursor().top();
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        top,
        Stroke::new(1.0, theme::LINE),
    );
    ui.add_space(10.0);

    let notes = app.updater.notes();
    if !notes.is_empty() {
        ui.label(
            RichText::new("What's new")
                .font(theme::medium(11.5))
                .color(theme::MUTED),
        );
        ui.add_space(3.0);
        ui.label(
            RichText::new(notes)
                .font(theme::regular(12.0))
                .color(theme::CREAM_DIM)
                .line_height(Some(17.0)),
        );
        ui.add_space(10.0);
    }

    let size = match app.updater.total() {
        Some(total) => megabytes(total),
        None if app.updater.received() > 0 => {
            format!("{} so far", megabytes(app.updater.received()))
        }
        None => "—".to_string(),
    };
    let state = match status {
        Status::Downloading { .. } => "Downloading",
        Status::Ready { .. } => "Ready to install",
        Status::Failed { .. } => "Paused",
        _ => "—",
    };
    detail_row(ui, "Version", app.updater.version().unwrap_or("—"));
    detail_row(ui, "Download", &size);
    detail_row(ui, "Status", state);

    if let Status::Failed { message } = status {
        ui.add_space(6.0);
        ui.label(
            RichText::new(message)
                .font(theme::regular(12.0))
                .color(theme::DANGER)
                .line_height(Some(17.0)),
        );
    }
    if matches!(status, Status::Downloading { .. }) {
        ui.add_space(8.0);
        progress_bar(ui, app.updater.received(), app.updater.total(), false);
    }

    ui.add_space(10.0);
    let button_width = (width - 24.0).max(120.0);
    match status {
        Status::Ready { .. } => {
            install = theme::primary_button(ui, "Install update", button_width).clicked();
        }
        Status::Failed { .. } => {
            resume = theme::primary_button(ui, "Resume download", button_width).clicked();
        }
        _ => {}
    }
    (install, resume)
}

fn status_glyph(ui: &mut egui::Ui, status: &Status) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
    let painter = ui.painter();
    match status {
        Status::Ready { .. } => {
            painter.circle_filled(rect.center(), 13.0, theme::CREAM);
            theme::draw_icon(painter, Icon::Check, rect.shrink(8.0), theme::NAVY);
        }
        Status::Failed { .. } => {
            painter.circle_filled(rect.center(), 13.0, theme::SURFACE_3);
            theme::draw_icon(painter, Icon::Download, rect.shrink(8.0), theme::DANGER);
        }
        _ => {
            painter.circle_filled(rect.center(), 13.0, theme::SURFACE_3);
            theme::draw_icon(painter, Icon::Download, rect.shrink(8.0), theme::CREAM);
        }
    }
}

fn chevron_button(ui: &mut egui::Ui, expanded: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(9), theme::SURFACE_3);
    }
    let center = rect.center();
    let stroke = Stroke::new(1.6, theme::MUTED);
    let lift = if expanded { -2.0 } else { 2.0 };
    ui.painter().line_segment(
        [
            Pos2::new(center.x - 4.5, center.y - lift),
            Pos2::new(center.x, center.y + lift),
        ],
        stroke,
    );
    ui.painter().line_segment(
        [
            Pos2::new(center.x, center.y + lift),
            Pos2::new(center.x + 4.5, center.y - lift),
        ],
        stroke,
    );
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

fn detail_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(theme::regular(12.0))
                .color(theme::MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .font(theme::medium(12.0))
                    .color(theme::INK),
            );
        });
    });
}

fn download_detail(received: u64, total: Option<u64>) -> String {
    match total.filter(|total| *total > 0) {
        Some(total) => format!(
            "{}% of {}",
            (received as f64 / total as f64 * 100.0).clamp(0.0, 100.0) as u32,
            megabytes(total)
        ),
        None => format!("{} downloaded", megabytes(received)),
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0)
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
