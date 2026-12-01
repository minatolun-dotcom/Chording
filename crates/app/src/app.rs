use std::path::{Path, PathBuf};

use chordai_core::library::Library;
use chordai_core::theory::Analysis;
use eframe::egui;

#[cfg(target_os = "android")]
use winit::platform::android::activity::AndroidApp;

use crate::ui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    Library,
    Analysis,
    Dictionary,
    About,
}

pub struct ChordaiApp {
    pub(crate) root: PathBuf,
    pub(crate) library: Option<Library>,
    pub(crate) selected_id: Option<String>,
    pub(crate) analysis: Option<Analysis>,
    pub(crate) screen: Screen,
    pub(crate) url_input: String,
    pub(crate) status: String,
    pub(crate) instrument: String,
    pub(crate) chord_query: String,
    pub(crate) selected_chord: Option<String>,
    pub(crate) waveform: Vec<f32>,
    #[cfg(target_os = "android")]
    pub(crate) android_app: Option<AndroidApp>,
}

#[cfg(not(target_os = "android"))]
fn desktop_root() -> PathBuf {
    if let Ok(path) = std::env::var("CHORDAI_DATA_DIR") {
        return PathBuf::from(path);
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/chordai-rs");
    }
    std::env::temp_dir().join("chordai-rs")
}

impl ChordaiApp {
    pub fn new(#[cfg(target_os = "android")] android_app: Option<AndroidApp>) -> Self {
        #[cfg(target_os = "android")]
        let root = android_app
            .as_ref()
            .and_then(|app| app.internal_data_path())
            .unwrap_or_else(|| PathBuf::from("."))
            .join("library");
        #[cfg(not(target_os = "android"))]
        let root = desktop_root();

        Self::with_root(
            root,
            #[cfg(target_os = "android")]
            android_app,
        )
    }

    fn with_root(
        root: PathBuf,
        #[cfg(target_os = "android")] android_app: Option<AndroidApp>,
    ) -> Self {
        let (library, status) = match Library::open(&root) {
            Ok(library) => (Some(library), "Ready.".to_string()),
            Err(err) => (None, format!("Could not open library: {err}")),
        };
        Self {
            root,
            library,
            selected_id: None,
            analysis: None,
            screen: Screen::Library,
            url_input: String::new(),
            status,
            instrument: "guitar".to_string(),
            chord_query: String::new(),
            selected_chord: Some("C".to_string()),
            waveform: Vec::new(),
            #[cfg(target_os = "android")]
            android_app,
        }
    }

    pub(crate) fn set_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
    }

    /// Load the stored analysis and a waveform preview for one library entry.
    pub(crate) fn select_entry(&mut self, id: &str) {
        self.selected_id = Some(id.to_string());
        self.analysis = None;
        self.waveform.clear();

        let Some(library) = &self.library else {
            return;
        };
        let Some(entry) = library.entry(id) else {
            return;
        };
        if let Some(analysis_file) = &entry.analysis_file {
            let path = self.root.join(analysis_file);
            if let Ok(text) = std::fs::read_to_string(path) {
                self.analysis = serde_json::from_str(&text).ok();
            }
        }
        self.waveform = waveform_preview(&self.root.join(&entry.audio_file));
    }

    pub(crate) fn inbox(&self) -> PathBuf {
        crate::android::inbox_path(&self.root)
    }
}

#[cfg(not(target_os = "android"))]
impl Default for ChordaiApp {
    fn default() -> Self {
        Self::new()
    }
}

/// Format an analysis as `(start, end, chord)` rows with `m:ss` times.
pub fn segments_to_rows(analysis: &Analysis) -> Vec<(String, String, String)> {
    analysis
        .segments
        .iter()
        .map(|segment| {
            (
                format_time(segment.start),
                format_time(segment.end),
                segment.chord.clone(),
            )
        })
        .collect()
}

fn format_time(seconds: f32) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

pub(crate) fn waveform_preview(path: &Path) -> Vec<f32> {
    const COLUMNS: usize = 600;
    let Ok(audio) = chordai_core::audio::decode(path) else {
        return Vec::new();
    };
    if audio.samples.is_empty() {
        return Vec::new();
    }
    let bucket = (audio.samples.len() / COLUMNS).max(1);
    audio
        .samples
        .chunks(bucket)
        .map(|chunk| {
            chunk
                .iter()
                .map(|sample| sample.abs())
                .fold(0.0f32, f32::max)
        })
        .collect()
}

impl eframe::App for ChordaiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("navigation").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Chord ai RS");
                ui.separator();
                for (screen, label) in [
                    (Screen::Library, "Library"),
                    (Screen::Analysis, "Analysis"),
                    (Screen::Dictionary, "Chords"),
                    (Screen::About, "About"),
                ] {
                    if ui.selectable_label(self.screen == screen, label).clicked() {
                        self.screen = screen;
                    }
                }
            });
        });

        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(&self.status);
        });

        egui::CentralPanel::default().show(ui, |ui| match self.screen {
            Screen::Library => ui::library::show(self, ui),
            Screen::Analysis => ui::analysis::show(self, ui),
            Screen::Dictionary => ui::dictionary::show(self, ui),
            Screen::About => ui::about(self, ui),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chordai_core::theory::ChordSegment;

    #[test]
    fn segments_to_rows_formats_time_and_labels() {
        let analysis = Analysis {
            segments: vec![
                ChordSegment {
                    start: 0.0,
                    end: 4.0,
                    chord: "C".into(),
                    confidence: 0.9,
                },
                ChordSegment {
                    start: 65.0,
                    end: 70.0,
                    chord: "F#m".into(),
                    confidence: 0.8,
                },
            ],
            ..Default::default()
        };

        assert_eq!(
            segments_to_rows(&analysis),
            vec![
                ("0:00".to_string(), "0:04".to_string(), "C".to_string()),
                ("1:05".to_string(), "1:10".to_string(), "F#m".to_string()),
            ]
        );
    }
}
