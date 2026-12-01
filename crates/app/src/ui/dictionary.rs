use std::collections::BTreeSet;
use std::sync::OnceLock;

use chordai_core::dictionary::{self, Fingering};
use eframe::egui;

use crate::app::ChordaiApp;

/// Unique, sorted chord names. Built once instead of per frame.
fn chord_names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut seen = BTreeSet::new();
        let mut names: Vec<String> = dictionary::chords()
            .iter()
            .filter(|chord| seen.insert(chord.name.clone()))
            .map(|chord| chord.name.clone())
            .collect();
        names.sort();
        names
    })
}

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    ui.heading("Chord dictionary");

    let instruments: Vec<String> = dictionary::tunings()
        .iter()
        .map(|tuning| tuning.instrument.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    ui.horizontal(|ui| {
        ui.label("Instrument");
        egui::ComboBox::from_id_salt("instrument")
            .selected_text(&app.instrument)
            .show_ui(ui, |ui| {
                for instrument in &instruments {
                    ui.selectable_value(&mut app.instrument, instrument.clone(), instrument);
                }
            });
        ui.label("Search");
        ui.add(
            egui::TextEdit::singleline(&mut app.chord_query)
                .hint_text("C, Am, M7…")
                .desired_width(160.0),
        );
    });

    let query = app.chord_query.trim().to_lowercase();
    let names: Vec<String> = chord_names()
        .iter()
        .filter(|name| query.is_empty() || name.to_lowercase().contains(&query))
        .take(250)
        .cloned()
        .collect();

    ui.separator();
    // Side by side needs room for the 220pt list and the fretboard; on a phone
    // in portrait stack them instead of pushing the fretboard off-screen.
    if ui.available_width() >= 520.0 {
        ui.horizontal_top(|ui| {
            chord_list(app, ui, &names, 360.0);
            ui.separator();
            chord_detail(app, ui);
        });
    } else {
        chord_list(app, ui, &names, 180.0);
        ui.separator();
        chord_detail(app, ui);
    }
}

fn chord_list(app: &mut ChordaiApp, ui: &mut egui::Ui, names: &[String], height: f32) {
    egui::ScrollArea::vertical()
        .id_salt("chord_list")
        .max_height(height)
        .max_width(220.0)
        .show(ui, |ui| {
            for name in names {
                let selected = app.selected_chord.as_deref() == Some(name.as_str());
                if ui.selectable_label(selected, name).clicked() {
                    app.selected_chord = Some(name.clone());
                }
            }
            if names.is_empty() {
                ui.label("No matching chord.");
            }
        });
}

fn chord_detail(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    ui.vertical(|ui| {
        let Some(name) = app.selected_chord.clone() else {
            ui.label("Pick a chord to see its fingering.");
            return;
        };
        ui.heading(&name);
        match dictionary::fingering(&name, &app.instrument) {
            Some(fingering) => draw_fretboard(ui, &fingering),
            None => {
                ui.label(format!(
                    "No fingering found for {name} on {}.",
                    app.instrument
                ));
            }
        }
    });
}

fn draw_fretboard(ui: &mut egui::Ui, fingering: &Fingering) {
    let strings = fingering.frets.len();
    if strings == 0 {
        return;
    }
    let (response, painter) = ui.allocate_painter(
        egui::vec2(ui.available_width().clamp(180.0, 280.0), 210.0),
        egui::Sense::hover(),
    );
    let rect = response.rect;
    let text_color = ui.visuals().text_color();
    let line_stroke = egui::Stroke::new(1.5, ui.visuals().widgets.noninteractive.fg_stroke.color);
    let dot_fill = ui.visuals().selection.bg_fill;

    let left = rect.left() + 34.0;
    let right = rect.right() - 20.0;
    let top = rect.top() + 34.0;
    let bottom = rect.bottom() - 14.0;
    let string_gap = (right - left) / (strings.saturating_sub(1)).max(1) as f32;

    let highest_fret = fingering.frets.iter().flatten().copied().max().unwrap_or(0);
    let first_fret = if highest_fret <= 5 {
        1
    } else {
        highest_fret - 4
    };
    let visible_frets = 5;
    let fret_gap = (bottom - top) / visible_frets as f32;

    // Strings.
    for string in 0..strings {
        let x = left + string as f32 * string_gap;
        painter.line_segment([egui::pos2(x, top), egui::pos2(x, bottom)], line_stroke);
    }
    // Frets; the nut is drawn thicker.
    for fret in 0..=visible_frets {
        let y = top + fret as f32 * fret_gap;
        let stroke = if fret == 0 && first_fret == 1 {
            egui::Stroke::new(4.0, line_stroke.color)
        } else {
            line_stroke
        };
        painter.line_segment([egui::pos2(left, y), egui::pos2(right, y)], stroke);
    }
    if first_fret > 1 {
        painter.text(
            egui::pos2(left - 12.0, top + fret_gap * 0.5),
            egui::Align2::RIGHT_CENTER,
            format!("{first_fret}fr"),
            egui::FontId::proportional(12.0),
            text_color,
        );
    }

    for (string, fret) in fingering.frets.iter().enumerate() {
        let x = left + string as f32 * string_gap;
        match fret {
            None => {
                painter.text(
                    egui::pos2(x, top - 10.0),
                    egui::Align2::CENTER_CENTER,
                    "×",
                    egui::FontId::proportional(14.0),
                    text_color,
                );
            }
            Some(0) => {
                painter.circle_stroke(egui::pos2(x, top - 10.0), 4.5, line_stroke);
            }
            Some(fret) if *fret >= first_fret && *fret < first_fret + visible_frets => {
                let y = top + (*fret - first_fret) as f32 * fret_gap + fret_gap * 0.5;
                painter.circle_filled(egui::pos2(x, y), 7.0, dot_fill);
                painter.text(
                    egui::pos2(x, y),
                    egui::Align2::CENTER_CENTER,
                    fret.to_string(),
                    egui::FontId::proportional(10.0),
                    ui.visuals().selection.stroke.color,
                );
            }
            _ => {}
        }
    }
}
