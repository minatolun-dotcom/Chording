pub mod analysis;
pub mod dictionary;
pub mod library;

use eframe::egui;

use crate::app::ChordaiApp;

pub fn about(_app: &mut ChordaiApp, ui: &mut egui::Ui) {
    ui.heading("About Chord ai RS");
    ui.add_space(8.0);
    ui.label(
        "A small Rust reimplementation of Chord ai: import audio, detect chords, key and BPM, \
         and browse a chord dictionary with generated fingerings.",
    );
    ui.add_space(8.0);
    ui.strong("Included");
    ui.label("• Chord timeline, key and BPM");
    ui.label("• Chord diagrams and dictionary");
    ui.label("• URL import (direct audio, YouTube, SoundCloud) and a file picker");
    ui.label("• A persistent local library");
    ui.add_space(8.0);
    ui.strong("Not included");
    ui.label("• Microphone / real-time recognition");
    ui.label("• Lyrics and stem separation");
    ui.label("• MIDI export and exact Chord ai ML parity");
    ui.add_space(8.0);
    ui.label("Analysis is deterministic DSP: chroma features plus template matching.");
}
