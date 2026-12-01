use chordai_core::library::LibraryEntry;
use eframe::egui;

use crate::app::{segments_to_rows, waveform_preview, ChordaiApp};

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    ui.heading("Analysis");

    let Some(selected_id) = app.selected_id.clone() else {
        ui.label("Select a library entry first.");
        return;
    };
    let entry: Option<LibraryEntry> = app
        .library
        .as_ref()
        .and_then(|library| library.entry(&selected_id))
        .cloned();
    let Some(entry) = entry else {
        ui.label("That library entry no longer exists.");
        return;
    };

    ui.label(&entry.title);
    ui.horizontal(|ui| {
        if ui.button("Analyse").clicked() {
            analyse(app, &entry);
        }
        if ui.button("Recompute waveform").clicked() {
            app.waveform = waveform_preview(&app.root.join(&entry.audio_file));
        }
    });

    draw_waveform(ui, &app.waveform);

    let Some(analysis) = &app.analysis else {
        ui.label("Not analysed yet. Press Analyse.");
        return;
    };

    ui.horizontal(|ui| {
        ui.label(format!(
            "Key: {}",
            analysis.key.as_deref().unwrap_or("—")
        ));
        ui.separator();
        ui.label(format!(
            "BPM: {}",
            analysis
                .bpm
                .map(|bpm| format!("{bpm:.0}"))
                .unwrap_or_else(|| "—".to_string())
        ));
        ui.separator();
        ui.label(format!("Duration: {}", format_duration(analysis.duration)));
        ui.separator();
        ui.label(format!("{} chord segments", analysis.segments.len()));
    });

    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("chord_timeline")
        .show(ui, |ui| {
            egui::Grid::new("chord_rows")
                .striped(true)
                .num_columns(3)
                .show(ui, |ui| {
                    ui.strong("Start");
                    ui.strong("End");
                    ui.strong("Chord");
                    ui.end_row();
                    for (start, end, chord) in segments_to_rows(analysis) {
                        ui.label(start);
                        ui.label(end);
                        ui.label(chord);
                        ui.end_row();
                    }
                });
        });
}

fn analyse(app: &mut ChordaiApp, entry: &LibraryEntry) {
    let path = app.root.join(&entry.audio_file);
    let audio = match chordai_core::audio::decode(&path) {
        Ok(audio) => audio,
        Err(err) => {
            app.set_status(format!("Could not decode audio: {err}"));
            return;
        }
    };
    let analysis = chordai_core::analysis::analyze(&audio);
    let stored = app
        .library
        .as_mut()
        .map(|library| library.set_analysis(&entry.id, &analysis));
    match stored {
        Some(Ok(())) => app.set_status(format!(
            "Analysed {} segments in {:.1}s.",
            analysis.segments.len(),
            analysis.duration
        )),
        Some(Err(err)) => app.set_status(format!("Could not save analysis: {err}")),
        None => app.set_status("Library is not available."),
    }
    app.analysis = Some(analysis);
    app.waveform = waveform_preview(&path);
}

fn format_duration(seconds: f32) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

fn draw_waveform(ui: &mut egui::Ui, samples: &[f32]) {
    let width = ui.available_width().max(200.0);
    let (response, painter) =
        ui.allocate_painter(egui::vec2(width, 96.0), egui::Sense::hover());
    let rect = response.rect;
    painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    if samples.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No waveform",
            egui::FontId::proportional(14.0),
            ui.visuals().weak_text_color(),
        );
        return;
    }

    let middle = rect.center().y;
    let half_height = rect.height() * 0.5 - 2.0;
    let step = rect.width() / samples.len() as f32;
    let stroke = egui::Stroke::new(1.0, ui.visuals().selection.bg_fill);
    for (index, sample) in samples.iter().enumerate() {
        let x = rect.left() + index as f32 * step;
        let amplitude = sample.clamp(0.0, 1.0) * half_height;
        painter.line_segment(
            [
                egui::pos2(x, middle - amplitude),
                egui::pos2(x, middle + amplitude),
            ],
            stroke,
        );
    }
}
