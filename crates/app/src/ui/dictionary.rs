//! The chord dictionary: search, instrument filter, root filter, a large
//! playable diagram and the matching chord names.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use chordai_core::dictionary;
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};

use crate::app::ChordaiApp;
use crate::ui::theme::{self, Icon};

const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

const INSTRUMENTS: [(&str, &str); 5] = [
    ("guitar", "Guitar"),
    ("bass", "Bass"),
    ("ukulele", "Uke"),
    ("mandolin", "Mandolin"),
    ("banjo", "Banjo"),
];

/// Unique chord names in dictionary order.
fn chord_names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut seen = BTreeSet::new();
        dictionary::chords()
            .iter()
            .filter(|chord| seen.insert(chord.name.clone()))
            .map(|chord| chord.name.clone())
            .collect()
    })
}

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let count = chord_names().len();

    ui.add_space(8.0);
    theme::title(ui, "Chords");
    ui.add_space(2.0);
    theme::caption(
        ui,
        format!(
            "{} chords, with shapes generated for each instrument.",
            with_commas(count)
        ),
    );
    ui.add_space(16.0);

    search(app, ui);
    ui.add_space(10.0);

    let selected_instrument = INSTRUMENTS
        .iter()
        .position(|(id, _)| *id == app.instrument)
        .unwrap_or(0);
    let labels: Vec<&str> = INSTRUMENTS.iter().map(|(_, label)| *label).collect();
    if let Some(index) = theme::segmented(ui, "instrument", &labels, selected_instrument) {
        app.instrument = INSTRUMENTS[index].0.to_string();
    }
    ui.add_space(10.0);

    roots(app, ui);
    ui.add_space(16.0);

    let names = filtered(app);
    detail(app, ui, &names);
    ui.add_space(16.0);

    let shown = names.len().min(150);

    ui.horizontal(|ui| {
        theme::section(ui, "All chords");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            theme::caption(
                ui,
                if names.len() > shown {
                    format!("{} of {}", with_commas(shown), with_commas(names.len()))
                } else {
                    with_commas(names.len())
                },
            );
        });
    });
    ui.add_space(8.0);

    if names.is_empty() {
        theme::card(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No chord matches that search.")
                        .font(theme::medium(14.0))
                        .color(theme::MUTED),
                );
                ui.add_space(8.0);
                if theme::secondary_button(ui, "Clear filters", 180.0).clicked() {
                    app.chord_query.clear();
                    app.chord_root = None;
                }
            });
        });
        return;
    }

    let gap = 8.0;
    let width = ((ui.available_width() - 2.0 * gap) / 3.0).max(80.0);
    let mut chosen: Option<String> = None;
    for row in names[..shown].chunks(3) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for name in row {
                let selected = app.selected_chord.as_deref() == Some(name.as_str());
                if chord_button(ui, name, selected, width).clicked() {
                    chosen = Some(name.clone());
                }
            }
        });
        ui.add_space(gap);
    }
    if let Some(name) = chosen {
        app.selected_chord = Some(name);
    }
    if names.len() > shown {
        ui.add_space(4.0);
        theme::caption(ui, "Refine the search to see the rest.");
    }
}

fn search(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(14), theme::SURFACE);
    let icon = Rect::from_center_size(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Vec2::splat(20.0),
    );
    theme::draw_icon(ui.painter(), Icon::Search, icon, theme::MUTED);

    let text_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 46.0, rect.top() + 6.0),
        Pos2::new(rect.right() - 12.0, rect.bottom() - 6.0),
    );
    ui.put(
        text_rect,
        egui::TextEdit::singleline(&mut app.chord_query)
            .hint_text(
                RichText::new("Search chords, e.g. Am7")
                    .font(theme::regular(14.0))
                    .color(theme::MUTED),
            )
            .font(theme::regular(14.5))
            .text_color(theme::INK)
            .frame(egui::Frame::NONE)
            .margin(Vec2::new(0.0, 11.0)),
    );

    if !app.chord_query.is_empty() {
        let clear = Rect::from_center_size(
            Pos2::new(rect.right() - 24.0, rect.center().y),
            Vec2::splat(30.0),
        );
        let response = ui.interact(clear, ui.scope_id().with("clear_search"), Sense::click());
        theme::draw_icon(
            ui.painter(),
            Icon::Close,
            Rect::from_center_size(clear.center(), Vec2::splat(17.0)),
            if response.hovered() {
                theme::INK
            } else {
                theme::MUTED
            },
        );
        if response.clicked() {
            app.chord_query.clear();
        }
    }
}

fn roots(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let mut chosen: Option<Option<String>> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(7.0, 7.0);
        if theme::chip(ui, "All", app.chord_root.is_none()).clicked() {
            chosen = Some(None);
        }
        for root in ROOTS {
            let selected = app.chord_root.as_deref() == Some(root);
            if theme::chip(ui, root, selected).clicked() {
                chosen = Some(Some(root.to_string()));
            }
        }
    });
    if let Some(root) = chosen {
        app.chord_root = root;
    }
}

fn detail(app: &mut ChordaiApp, ui: &mut egui::Ui, names: &[String]) {
    let name = app
        .selected_chord
        .clone()
        .filter(|selected| names.is_empty() || names.iter().any(|name| name == selected))
        .or_else(|| names.first().cloned())
        .unwrap_or_else(|| "C".to_string());
    let fingering = dictionary::fingering(&name, &app.instrument);
    let open_notes = theme::tuning_notes(&app.instrument);
    let notes = dictionary::chords()
        .iter()
        .find(|chord| chord.name == name)
        .map(|chord| chord.notes.join("  "))
        .unwrap_or_default();
    let instrument = INSTRUMENTS
        .iter()
        .find(|(id, _)| *id == app.instrument)
        .map(|(_, label)| label.to_string())
        .unwrap_or_else(|| app.instrument.clone());

    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new(&name)
                        .font(theme::light(38.0))
                        .color(theme::CREAM),
                );
                ui.label(
                    RichText::new(if notes.is_empty() {
                        instrument.clone()
                    } else {
                        format!("{notes}  ·  {instrument}")
                    })
                    .font(theme::regular(12.5))
                    .color(theme::MUTED),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, color) = if fingering.is_some() {
                    ("Shape ready", theme::CREAM)
                } else {
                    ("No shape", theme::MUTED)
                };
                ui.label(RichText::new(label).font(theme::medium(11.0)).color(color));
            });
        });
        ui.add_space(10.0);

        let board_height = 176.0;
        theme::fretboard(
            ui,
            Vec2::new(ui.available_width(), board_height),
            fingering.as_ref(),
            &open_notes,
        );

        if fingering.is_none() {
            ui.add_space(4.0);
            theme::caption(
                ui,
                format!(
                    "No generated shape for {name} on the {}. Try another instrument.",
                    instrument.to_lowercase()
                ),
            );
        }
    });
}

fn with_commas(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(character);
    }
    out
}

fn filtered(app: &ChordaiApp) -> Vec<String> {
    let query = app.chord_query.trim().to_lowercase();
    chord_names()
        .iter()
        .filter(|name| {
            let matches_query = query.is_empty() || name.to_lowercase().contains(query.as_str());
            let matches_root = app
                .chord_root
                .as_deref()
                .is_none_or(|root| chord_root(name) == root);
            matches_query && matches_root
        })
        .cloned()
        .collect()
}

/// The root of a chord label, normalised to the sharp spelling used by the
/// root chips. The dictionary contains both `Bb…` and `A#…` chords, so a flat
/// chord must still match the `A#` chip or it becomes unreachable by tapping.
fn chord_root(name: &str) -> &str {
    let mut end = name
        .char_indices()
        .next()
        .map(|(_, character)| character.len_utf8())
        .unwrap_or(0);
    if let Some(character) = name[end..].chars().next()
        && matches!(character, '#' | 'b')
    {
        end += 1;
    }
    match &name[..end] {
        "Ab" => "G#",
        "Bb" => "A#",
        "Db" => "C#",
        "Eb" => "D#",
        "Gb" => "F#",
        root => root,
    }
}

fn chord_button(ui: &mut egui::Ui, name: &str, selected: bool, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 44.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(12), theme::CREAM);
    } else {
        painter.rect_filled(
            rect,
            CornerRadius::same(12),
            if response.hovered() {
                theme::SURFACE_3
            } else {
                theme::SURFACE_2
            },
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.0, theme::LINE),
            StrokeKind::Inside,
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        name,
        theme::medium(14.0),
        if selected { theme::NAVY } else { theme::INK },
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_roots_share_a_chip_with_their_sharp_spelling() {
        for (flat, sharp) in [
            ("Ab", "G#"),
            ("Bb", "A#"),
            ("Db", "C#"),
            ("Eb", "D#"),
            ("Gb", "F#"),
        ] {
            assert_eq!(chord_root(&format!("{flat}m7")), sharp);
        }
        assert_eq!(chord_root("Cmaj7"), "C");
        assert_eq!(chord_root("F#maj9"), "F#");
    }

    #[test]
    fn every_chord_is_reachable_from_a_root_chip() {
        assert!(
            chord_names()
                .iter()
                .all(|name| ROOTS.contains(&chord_root(name)))
        );
    }
}
