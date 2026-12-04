pub mod analysis;
pub mod library;
pub mod theme;
pub mod tuner;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::app::{ChordaiApp, Screen};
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
            (Screen::Tuner, Icon::Note, "Tuner"),
        ] {
            let response = nav_item(ui, icon, label, app.screen == screen, width / 2.0);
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
