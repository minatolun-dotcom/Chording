use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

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

/// Long-running work kept off the UI thread.
pub(crate) enum Job {
    Analyse {
        id: String,
        rx: Receiver<Result<(Analysis, Vec<f32>), String>>,
    },
    Waveform {
        rx: Receiver<Vec<f32>>,
    },
    Download {
        inbox: PathBuf,
        rx: Receiver<Result<(), String>>,
    },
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
    pub(crate) jobs: Vec<Job>,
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
            Ok(library) => {
                let status = match library.recovered_from() {
                    Some(path) => format!(
                        "Previous library index was unreadable; moved it to {} and started fresh.",
                        path.display()
                    ),
                    None => "Ready.".to_string(),
                };
                (Some(library), status)
            }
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
            jobs: Vec::new(),
            #[cfg(target_os = "android")]
            android_app,
        }
    }

    pub(crate) fn set_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.jobs
            .iter()
            .any(|job| matches!(job, Job::Analyse { .. } | Job::Download { .. }))
    }

    /// Load the stored analysis and start a background waveform preview.
    pub(crate) fn select_entry(&mut self, id: &str) {
        self.selected_id = Some(id.to_string());
        self.analysis = None;
        self.waveform.clear();

        let (analysis_path, audio_path) =
            match self.library.as_ref().and_then(|library| library.entry(id)) {
                Some(entry) => (
                    entry
                        .analysis_file
                        .as_ref()
                        .map(|file| self.root.join(file)),
                    Some(self.root.join(&entry.audio_file)),
                ),
                None => (None, None),
            };

        if let Some(path) = analysis_path
            && let Ok(text) = std::fs::read_to_string(path)
        {
            self.analysis = serde_json::from_str(&text).ok();
        }
        if let Some(path) = audio_path {
            self.spawn_waveform(path);
        }
    }

    pub(crate) fn spawn_waveform(&mut self, path: PathBuf) {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(waveform_preview(&path));
        });
        self.jobs.push(Job::Waveform { rx: receiver });
    }

    pub(crate) fn start_analysis(&mut self, id: &str, path: PathBuf) {
        let (sender, receiver) = mpsc::channel();
        let id = id.to_string();
        std::thread::spawn(move || {
            let result = (|| -> Result<(Analysis, Vec<f32>), String> {
                let audio = chordai_core::audio::decode(&path)
                    .map_err(|err| format!("Could not decode audio: {err}"))?;
                let analysis = chordai_core::analysis::analyze(&audio);
                let waveform = waveform_from_samples(&audio.samples);
                Ok((analysis, waveform))
            })();
            let _ = sender.send(result);
        });
        self.jobs.push(Job::Analyse { id, rx: receiver });
    }

    pub(crate) fn start_download(&mut self, url: String, destination: PathBuf, inbox: PathBuf) {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                chordai_core::source::download(&url, &destination).map_err(|err| err.to_string());
            let _ = sender.send(result);
        });
        self.jobs.push(Job::Download {
            inbox,
            rx: receiver,
        });
    }

    fn poll_jobs(&mut self) {
        let jobs = std::mem::take(&mut self.jobs);
        let mut pending = Vec::new();
        for job in jobs {
            match job {
                Job::Analyse { id, rx } => match rx.try_recv() {
                    Ok(Ok((analysis, waveform))) => {
                        let stored = self
                            .library
                            .as_mut()
                            .map(|library| library.set_analysis(&id, &analysis));
                        match stored {
                            Some(Ok(())) => self.set_status(format!(
                                "Analysed {} segments in {:.1}s.",
                                analysis.segments.len(),
                                analysis.duration
                            )),
                            Some(Err(err)) => {
                                self.set_status(format!("Could not save analysis: {err}"))
                            }
                            None => self.set_status("Library is not available."),
                        }
                        self.analysis = Some(analysis);
                        self.waveform = waveform;
                    }
                    Ok(Err(err)) => self.set_status(err),
                    Err(TryRecvError::Empty) => pending.push(Job::Analyse { id, rx }),
                    Err(TryRecvError::Disconnected) => {
                        self.set_status("Analysis stopped unexpectedly.")
                    }
                },
                Job::Waveform { rx } => match rx.try_recv() {
                    Ok(waveform) => self.waveform = waveform,
                    Err(TryRecvError::Empty) => pending.push(Job::Waveform { rx }),
                    Err(TryRecvError::Disconnected) => {}
                },
                Job::Download { inbox, rx } => match rx.try_recv() {
                    Ok(Ok(())) => {
                        let result = self
                            .library
                            .as_mut()
                            .map(|library| library.scan_inbox(&inbox));
                        match result {
                            Some(Ok(imported)) => {
                                self.url_input.clear();
                                self.set_status(format!(
                                    "Downloaded and imported {imported} file(s)."
                                ));
                            }
                            Some(Err(err)) => self.set_status(format!("Import failed: {err}")),
                            None => self.set_status("Library is not available."),
                        }
                    }
                    Ok(Err(err)) => self.set_status(format!("Download failed: {err}")),
                    Err(TryRecvError::Empty) => pending.push(Job::Download { inbox, rx }),
                    Err(TryRecvError::Disconnected) => {
                        self.set_status("Download stopped unexpectedly.")
                    }
                },
            }
        }
        self.jobs = pending;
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
    match chordai_core::audio::decode(path) {
        Ok(audio) => waveform_from_samples(&audio.samples),
        Err(_) => Vec::new(),
    }
}

fn waveform_from_samples(samples: &[f32]) -> Vec<f32> {
    const COLUMNS: usize = 600;
    if samples.is_empty() {
        return Vec::new();
    }
    let bucket = (samples.len() / COLUMNS).max(1);
    samples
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
        self.poll_jobs();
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
