use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use chordai_core::analysis::ChordComplexity;
use chordai_core::library::Library;
use chordai_core::theory::{ANALYSIS_REVISION, Analysis};
use eframe::egui;

#[cfg(target_os = "android")]
use winit::platform::android::activity::AndroidApp;

use crate::android::Insets;
use crate::player::Player;
use crate::ui;
use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    Library,
    Analysis,
    Tuner,
    History,
}

/// Chord vocabulary every analysis uses. The old Basic/Precise switch lived in
/// Settings; the plain triads remain the one the app always ships with.
const CHORD_DETAIL: ChordComplexity = ChordComplexity::Basic;

/// Where an imported song has got to. The fetch and the analysis that follows
/// it are one job to the user, so the overlay reports them as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImportPhase {
    Downloading,
    Analysing,
    Failed,
}

pub(crate) struct ImportFlow {
    pub(crate) video_id: String,
    pub(crate) title: String,
    pub(crate) received: u64,
    /// Total bytes, once the server has said how large the track is.
    pub(crate) total: Option<u64>,
    pub(crate) phase: ImportPhase,
    /// When the current phase began. The download carries a real measure of its
    /// own, but the analysis has none, so it eases off this clock instead.
    pub(crate) phase_at: Instant,
    pub(crate) error: Option<String>,
}

impl ImportFlow {
    /// Share of the whole job done, from 0 to 1, as a single bar. The fetch is
    /// the only part with a real size, so it fills the first four fifths; the
    /// analysis then eases toward the end, and the result lands the last step.
    pub(crate) fn progress(&self) -> f32 {
        match self.phase {
            ImportPhase::Downloading => match self.total.filter(|total| *total > 0) {
                Some(total) => 0.8 * (self.received as f32 / total as f32).clamp(0.0, 1.0),
                // The stream URL is still resolving, so nothing honest can be
                // shown yet: creep a little rather than sit dead on zero.
                None => (self.phase_at.elapsed().as_secs_f32() * 0.02).min(0.15),
            },
            ImportPhase::Analysing => {
                let elapsed = self.phase_at.elapsed().as_secs_f32();
                0.8 + 0.18 * (1.0 - (-elapsed / 4.0).exp())
            }
            ImportPhase::Failed => 0.0,
        }
    }
}

/// What the download thread reports back to the UI.
pub(crate) enum DownloadEvent {
    Progress { received: u64, total: Option<u64> },
    Done(Result<(), String>),
}

/// One user correction to a detected chord, kept so it can be undone.
pub(crate) struct ChordEdit {
    pub(crate) index: usize,
    /// The chord label that was replaced.
    pub(crate) chord: String,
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
        rx: Receiver<DownloadEvent>,
    },
}

pub struct ChordaiApp {
    pub(crate) root: PathBuf,
    pub(crate) library: Option<Library>,
    pub(crate) selected_id: Option<String>,
    pub(crate) analysis: Option<Analysis>,
    pub(crate) screen: Screen,
    pub(crate) url_input: String,
    /// Home-page song search, separate from the chord dictionary query.
    pub(crate) song_query: String,
    /// Debounced YouTube results for `song_query`.
    pub(crate) search: crate::search::Search,
    /// The song being brought in right now, drawn as one overlay above the
    /// search results across both its download and its analysis.
    pub(crate) import: Option<ImportFlow>,
    /// The add-from-a-link overlay; the file picker is opened directly.
    pub(crate) link_open: bool,
    /// Segment being corrected in the chord editor, if the editor is open.
    pub(crate) editing_segment: Option<usize>,
    pub(crate) edit_text: String,
    pub(crate) edit_error: Option<String>,
    /// Corrections made this session, newest last.
    pub(crate) undo_chords: Vec<ChordEdit>,
    pub(crate) waveform: Vec<f32>,
    /// Time the user last tapped on the chord timeline, if any.
    pub(crate) cursor_time: Option<f32>,
    /// Song id awaiting delete confirmation.
    pub(crate) confirm_delete: Option<String>,
    /// Last time the import inbox was inspected, throttles resume scans.
    pub(crate) inbox_scan_at: Option<Instant>,
    pub(crate) insets: Insets,
    /// False while the Android decor view is not yet attached and the insets
    /// are still the startup fallback.
    pub(crate) insets_ready: bool,
    pub(crate) jobs: Vec<Job>,
    /// Microphone and the last note heard by the tuner.
    pub(crate) tuner: crate::tuner::Tuner,
    /// True while a waveform drag is driving playback, so the playhead follows
    /// the finger instead of the audio clock.
    pub(crate) jogging: bool,
    /// Throttles re-seeks during a backwards jog: the platform player cannot
    /// run backwards, so it is moved back and kept playing.
    pub(crate) jog_seek_at: Option<Instant>,
    /// Last rate sent to the player, so a drag does not re-configure the audio
    /// engine on every frame.
    pub(crate) jog_rate: f32,
    /// When that rate was last sent; every change is a JNI round trip.
    pub(crate) jog_rate_at: Option<Instant>,
    /// Leftmost visible second of the timeline; `None` until it is placed.
    pub(crate) timeline_offset: Option<f32>,
    /// Jump the timeline back to the playhead after a seek or a fresh play.
    pub(crate) follow_cursor: bool,
    /// Seconds per second of glide left over after a flick of the timeline.
    pub(crate) timeline_momentum: f32,
    /// Launch-time update check and downloaded APK.
    pub(crate) updater: crate::update::Updater,
    /// Result of the asynchronous installer launch, polled from `draw`.
    #[cfg(target_os = "android")]
    pub(crate) install_rx: Option<Receiver<Result<(), String>>>,
    /// Audio playback for the selected song.
    pub(crate) player: Player,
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

        #[cfg(target_os = "android")]
        let insets = android_app.as_ref().and_then(crate::android::system_insets);
        #[cfg(not(target_os = "android"))]
        let insets = Some(Insets::default());

        // `onCreate` runs before the decor view is attached, so the first read
        // can fail. Start with safe padding and retry from `draw` later.
        // The tuner's microphone calls are posted back to the activity later,
        // so keep a handle before the app owns its copy.
        #[cfg(target_os = "android")]
        if let Some(app) = android_app.as_ref() {
            crate::android::remember_app(app);
        }

        let (initial, ready) = match insets {
            Some(insets) => (insets, true),
            None => (
                Insets {
                    top: 24.0,
                    bottom: 24.0,
                    ..Insets::default()
                },
                false,
            ),
        };
        let mut app = Self::with_root(
            root,
            initial,
            #[cfg(target_os = "android")]
            android_app,
        );
        app.insets_ready = ready;
        // A permission granted in an earlier session should not need a tap.
        crate::android::refresh_mic_permission();
        app.tuner.mic = crate::android::mic_permission();
        #[cfg(target_os = "android")]
        {
            // Check only on Android: the installer is an Android component and
            // desktop builds are normally run from source.
            let updates = app.root.with_file_name("updates");
            app.updater = crate::update::Updater::check(updates);
        }
        app
    }

    /// Replace the startup inset guess once Android's view is attached.
    #[cfg(target_os = "android")]
    fn refresh_insets(&mut self) {
        if self.insets_ready {
            return;
        }
        if let Some(insets) = self
            .android_app
            .as_ref()
            .and_then(crate::android::system_insets)
        {
            self.insets = insets;
            self.insets_ready = true;
        }
    }

    #[cfg(not(target_os = "android"))]
    fn refresh_insets(&mut self) {}

    pub(crate) fn with_root(
        root: PathBuf,
        insets: Insets,
        #[cfg(target_os = "android")] android_app: Option<AndroidApp>,
    ) -> Self {
        let library = match Library::open(&root) {
            Ok(library) => {
                if let Some(path) = library.recovered_from() {
                    log::warn!(
                        "Previous library index was unreadable; moved it to {} and started fresh.",
                        path.display()
                    );
                }
                Some(library)
            }
            Err(err) => {
                log::error!("Could not open library: {err}");
                None
            }
        };
        #[cfg(target_os = "android")]
        let player = Player::new(android_app.clone());
        #[cfg(not(target_os = "android"))]
        let player = Player::new();
        Self {
            root,
            library,
            selected_id: None,
            analysis: None,
            screen: Screen::Library,
            url_input: String::new(),
            song_query: String::new(),
            search: crate::search::Search::new(),
            import: None,
            link_open: false,
            editing_segment: None,
            edit_text: String::new(),
            edit_error: None,
            undo_chords: Vec::new(),
            waveform: Vec::new(),
            cursor_time: None,
            confirm_delete: None,
            inbox_scan_at: None,
            insets,
            insets_ready: true,
            jobs: Vec::new(),
            tuner: crate::tuner::Tuner::new(),
            jogging: false,
            jog_seek_at: None,
            jog_rate: 1.0,
            jog_rate_at: None,
            timeline_offset: None,
            follow_cursor: false,
            timeline_momentum: 0.0,
            updater: crate::update::Updater::default(),
            #[cfg(target_os = "android")]
            install_rx: None,
            player,
            #[cfg(target_os = "android")]
            android_app,
        }
    }

    /// Status messages are no longer shown as a snackbar; keep them in the log
    /// so failures are still visible in a bug report.
    pub(crate) fn set_status(&mut self, message: impl Into<String>) {
        log::info!("{}", message.into());
    }

    /// Show Android's microphone prompt from the tuner.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn request_microphone(&mut self) {
        crate::android::request_mic();
        self.tuner.mic = crate::android::MicPermission::Unknown;
    }

    fn entry_ids(&self) -> Vec<String> {
        self.library
            .as_ref()
            .map(|library| {
                library
                    .entries()
                    .iter()
                    .map(|entry| entry.id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Open the most recently added song and start its analysis immediately.
    fn open_newest_import(&mut self, before: &[String]) {
        let new_id = newest_import(self.library.as_ref(), before);
        if let Some(id) = new_id {
            self.select_entry(&id);
            self.screen = Screen::Analysis;
        }
    }

    /// Start the analysis for a freshly imported song without leaving the
    /// page, so the import overlay can stay above the search results. The
    /// query is kept so the results remain behind the overlay.
    fn prepare_import(&mut self, before: &[String]) {
        let Some(id) = newest_import(self.library.as_ref(), before) else {
            return;
        };
        let query = std::mem::take(&mut self.song_query);
        self.select_entry(&id);
        self.song_query = query;
    }

    /// Report an import that cannot finish. The overlay keeps the reason on
    /// screen until it is dismissed.
    fn fail_import(&mut self, message: String) {
        self.set_status(message.clone());
        if let Some(flow) = self.import.as_mut() {
            flow.phase = ImportPhase::Failed;
            flow.phase_at = Instant::now();
            flow.error = Some(message);
        }
        self.screen = Screen::Library;
    }

    pub(crate) fn selected_audio_path(&self) -> Option<PathBuf> {
        let id = self.selected_id.as_deref()?;
        let entry = self.library.as_ref()?.entry(id)?;
        Some(self.root.join(&entry.audio_file))
    }

    /// Seconds of leading silence skipped in the timeline. Playback works in
    /// the original file's time, so it adds this offset.
    fn audio_trim(&self) -> f32 {
        self.analysis
            .as_ref()
            .map(|analysis| analysis.trim_start)
            .unwrap_or(0.0)
    }

    pub(crate) fn toggle_play(&mut self) {
        if self.player.is_playing() {
            self.player.pause();
            // Keep the playhead exactly where the clock stopped so the next
            // play does not seek backwards by a frame or two.
            if let Some(position) = self.player.position() {
                let trim = self.audio_trim();
                self.cursor_time = Some((position - trim).max(0.0));
            }
            self.set_status("Paused.");
            return;
        }
        let Some(path) = self.selected_audio_path() else {
            self.set_status("That song is no longer in the library.");
            return;
        };
        let from = self.cursor_time.unwrap_or(0.0);
        let trim = self.audio_trim();
        // Pausing keeps the file open, so resuming is immediate. Reopening it
        // each time made the button feel like it had lagged behind the tap.
        let started = if self.player.is_loaded() {
            // Seek only when the cursor moved while paused. Seeking right
            // before resume restarted the platform player and made the
            // playhead stutter on every play tap.
            let current = (self.player.position().unwrap_or(from + trim) - trim).max(0.0);
            if (from - current).abs() > 0.02 {
                self.player.seek(from + trim);
            }
            self.player.resume()
        } else {
            self.player.play(&path, from + trim)
        };
        match started {
            Ok(()) => {
                self.follow_cursor = true;
                self.set_status("Playing.");
            }
            Err(error) => self.set_status(error),
        }
    }

    pub(crate) fn seek_playback(&mut self, seconds: f32) {
        self.cursor_time = Some(seconds);
        self.follow_cursor = true;
        self.timeline_momentum = 0.0;
        if self.player.is_playing() {
            let trim = self.audio_trim();
            self.player.seek(seconds + trim);
        }
    }

    /// Move the playhead while paused without starting playback.
    pub(crate) fn scrub_to(&mut self, seconds: f32) {
        self.cursor_time = Some(seconds);
    }

    pub(crate) fn stop_playback(&mut self) {
        self.jogging = false;
        self.jog_seek_at = None;
        self.jog_rate = 1.0;
        self.jog_rate_at = None;
        self.player.stop();
    }

    /// Move the playhead with a waveform drag and let the audio follow the
    /// swipe. A forward swipe plays at the swipe rate; playback cannot run
    /// backwards, so a backwards swipe re-seeks and keeps sounding forward.
    pub(crate) fn jog_playback(&mut self, time: f32, rate: f32) {
        self.cursor_time = Some(time);
        self.follow_cursor = false;
        if !self.player.is_playing() {
            return;
        }
        self.jogging = true;
        if rate > 0.0 {
            let speed = rate.clamp(0.5, 4.0);
            let due = self
                .jog_rate_at
                .is_none_or(|at| at.elapsed() >= Duration::from_millis(120));
            if due && (speed - self.jog_rate).abs() >= 0.05 {
                self.player.set_speed(speed);
                self.jog_rate = speed;
                self.jog_rate_at = Some(Instant::now());
            }
        } else {
            self.player.set_speed(1.0);
            let due = self
                .jog_seek_at
                .is_none_or(|at| at.elapsed() >= Duration::from_millis(90));
            if due {
                let trim = self.audio_trim();
                self.player.seek(time + trim);
                self.jog_seek_at = Some(Instant::now());
            }
        }
    }

    /// Settle playback where the swipe left the playhead and return to 1x.
    pub(crate) fn end_jog(&mut self, time: f32) {
        self.jogging = false;
        self.jog_seek_at = None;
        self.jog_rate_at = None;
        self.cursor_time = Some(time);
        if self.player.is_playing() {
            self.player.set_speed(1.0);
            let trim = self.audio_trim();
            self.player.seek(time + trim);
        }
        self.jog_rate = 1.0;
        self.follow_cursor = true;
    }

    pub(crate) fn update_playhead(&mut self) {
        if !self.player.is_playing() {
            // A song that stopped on its own must not leave the playhead stuck
            // on the last jog position.
            self.jogging = false;
            return;
        }
        if self.jogging {
            return;
        }
        if let Some(position) = self.player.position() {
            let trim = self.audio_trim();
            let position = (position - trim).max(0.0);
            self.cursor_time = Some(position);
            let duration = self
                .analysis
                .as_ref()
                .map(|analysis| analysis.duration)
                .unwrap_or(f32::INFINITY);
            if position >= duration {
                self.player.stop();
                self.set_status("Playback finished.");
            }
        }
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.jobs
            .iter()
            .any(|job| matches!(job, Job::Analyse { .. } | Job::Download { .. }))
    }

    /// Load the stored analysis and start a background waveform preview.
    pub(crate) fn select_entry(&mut self, id: &str) {
        self.stop_playback();
        self.selected_id = Some(id.to_string());
        // Coming back to the home screen should show a clean search field, not
        // the query that found this song.
        self.song_query.clear();
        self.analysis = None;
        self.waveform.clear();
        self.cursor_time = None;
        self.confirm_delete = None;
        self.editing_segment = None;
        self.edit_text.clear();
        self.edit_error = None;
        self.undo_chords.clear();
        self.timeline_offset = None;
        self.follow_cursor = false;
        self.timeline_momentum = 0.0;
        self.jogging = false;
        self.jog_seek_at = None;
        // A preview for the previous song must not land on this one.
        self.jobs.retain(|job| !matches!(job, Job::Waveform { .. }));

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
        // A cached timeline made with the old chord vocabulary or by an older
        // detector must not be shown as if it came from this build. Dropping
        // it here makes the song re-analyse on open, with no extra tap.
        if self.analysis.as_ref().is_some_and(|analysis| {
            analysis.complexity != CHORD_DETAIL || analysis.revision != ANALYSIS_REVISION
        }) {
            self.analysis = None;
        }
        let has_analysis = self.analysis.is_some();
        if let Some(path) = audio_path {
            if has_analysis {
                self.spawn_waveform(path);
            } else {
                self.set_status("Analysing on this device…");
                self.start_analysis(id, path);
            }
        }
    }

    pub(crate) fn waveform_pending(&self) -> bool {
        self.jobs
            .iter()
            .any(|job| matches!(job, Job::Waveform { .. }))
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
        let complexity = CHORD_DETAIL;
        // Keep the practice view across a re-analysis: it is a display choice,
        // not part of the detection the user asked to redo.
        let view = self
            .analysis
            .as_ref()
            .map(|analysis| (analysis.transpose, analysis.capo))
            .unwrap_or((0, 0));
        self.editing_segment = None;
        self.edit_text.clear();
        self.edit_error = None;
        self.undo_chords.clear();
        std::thread::spawn(move || {
            let result = (|| -> Result<(Analysis, Vec<f32>), String> {
                let (audio, trim) = chordai_core::audio::decode_trimmed(&path)
                    .map_err(|err| format!("Could not decode audio: {err}"))?;
                let mut analysis = chordai_core::analysis::analyze_with(&audio, complexity);
                analysis.transpose = view.0;
                analysis.capo = view.1;
                analysis.trim_start = trim;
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
            // One update per read would flood the UI thread; a few per second
            // still looks continuous on a short bar.
            let mut last = Instant::now() - Duration::from_secs(1);
            let result = chordai_core::source::download_with_progress(
                &url,
                &destination,
                |received, total| {
                    if last.elapsed() < Duration::from_millis(120) {
                        return;
                    }
                    last = Instant::now();
                    let _ = sender.send(DownloadEvent::Progress { received, total });
                },
            )
            .map_err(|err| err.to_string());
            let _ = sender.send(DownloadEvent::Done(result));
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
                        let selected = self.selected_id.as_deref() == Some(id.as_str());
                        // An imported song finishes its journey here: the
                        // overlay closes and the finished song opens itself.
                        let finishes_import = self
                            .import
                            .as_ref()
                            .is_some_and(|flow| flow.phase == ImportPhase::Analysing)
                            && selected;
                        let stored = self
                            .library
                            .as_mut()
                            .map(|library| library.set_analysis(&id, &analysis));
                        match stored {
                            Some(Ok(())) if selected => self.set_status(format!(
                                "Analysed {} chord changes in {:.1}s.",
                                analysis.segments.len(),
                                analysis.duration
                            )),
                            Some(Ok(())) => {}
                            Some(Err(err)) => {
                                self.set_status(format!("Could not save analysis: {err}"))
                            }
                            None => self.set_status("Library is not available."),
                        }
                        if !selected {
                            continue;
                        }
                        self.editing_segment = None;
                        self.edit_text.clear();
                        self.edit_error = None;
                        self.undo_chords.clear();
                        self.analysis = Some(analysis);
                        self.waveform = waveform;
                        self.cursor_time = None;
                        if finishes_import {
                            self.import = None;
                            self.song_query.clear();
                            self.screen = Screen::Analysis;
                        }
                    }
                    Ok(Err(err)) => {
                        if let Some(flow) = self.import.as_mut()
                            && flow.phase == ImportPhase::Analysing
                        {
                            flow.phase = ImportPhase::Failed;
                            flow.phase_at = Instant::now();
                            flow.error = Some(err.clone());
                        }
                        self.set_status(err);
                    }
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
                    Ok(DownloadEvent::Progress { received, total }) => {
                        if let Some(flow) = self.import.as_mut() {
                            flow.received = received;
                            flow.total = total;
                        }
                        pending.push(Job::Download { inbox, rx });
                    }
                    Ok(DownloadEvent::Done(Ok(()))) => {
                        let before = self.entry_ids();
                        let result = self
                            .library
                            .as_mut()
                            .map(|library| library.scan_inbox(&inbox));
                        match result {
                            Some(Ok(imported)) if imported > 0 => {
                                self.url_input.clear();
                                self.set_status(format!(
                                    "Downloaded and imported {imported} file(s)."
                                ));
                                if self.import.is_some() {
                                    // The overlay stays up and the bar carries
                                    // straight on into the analysis.
                                    if let Some(flow) = self.import.as_mut() {
                                        flow.phase = ImportPhase::Analysing;
                                        flow.phase_at = Instant::now();
                                        flow.received = flow.total.unwrap_or(flow.received);
                                    }
                                    self.prepare_import(&before);
                                } else {
                                    self.open_newest_import(&before);
                                }
                            }
                            Some(Ok(_)) => self.fail_import(
                                "The file was downloaded but could not be imported.".to_string(),
                            ),
                            Some(Err(err)) => self.fail_import(format!("Import failed: {err}")),
                            None => self.fail_import("Library is not available.".to_string()),
                        }
                    }
                    Ok(DownloadEvent::Done(Err(err))) => {
                        self.fail_import(format!("Download failed: {err}"));
                    }
                    Err(TryRecvError::Empty) => pending.push(Job::Download { inbox, rx }),
                    Err(TryRecvError::Disconnected) => {
                        self.fail_import("Download stopped unexpectedly.".to_string());
                    }
                },
            }
        }
        // Append rather than replace: opening a finished download starts its
        // analysis here, and that job must survive this poll.
        self.jobs.append(&mut pending);
    }

    pub(crate) fn reanalyse(&mut self) {
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        let Some(entry) = self
            .library
            .as_ref()
            .and_then(|library| library.entry(&id))
            .cloned()
        else {
            self.set_status("That song is no longer in the library.");
            return;
        };
        let path = self.root.join(&entry.audio_file);
        self.jobs.retain(|job| !matches!(job, Job::Analyse { .. }));
        self.set_status("Analysing on this device…");
        self.start_analysis(&id, path);
    }

    /// Write the current analysis, including chord corrections and the
    /// transpose/capo view, back to the library.
    pub(crate) fn save_analysis(&mut self) {
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        let Some(analysis) = self.analysis.as_ref() else {
            return;
        };
        match self
            .library
            .as_mut()
            .map(|library| library.set_analysis(&id, analysis))
        {
            Some(Ok(())) => {}
            Some(Err(error)) => self.set_status(format!("Could not save analysis: {error}")),
            None => self.set_status("Library is not available."),
        }
    }

    /// Open the chord editor on a detected segment.
    pub(crate) fn begin_chord_edit(&mut self, index: usize) {
        let Some(segment) = self
            .analysis
            .as_ref()
            .and_then(|analysis| analysis.segments.get(index))
        else {
            return;
        };
        self.editing_segment = Some(index);
        self.edit_text = segment.chord.clone();
        self.edit_error = None;
    }

    /// Replace one detected chord and remember the old label for undo.
    pub(crate) fn apply_chord_edit(&mut self, index: usize, chord: &str) {
        let chord = chord.trim();
        if chord.is_empty() {
            self.edit_error = Some("Type a chord name first.".to_string());
            return;
        }
        if !chordai_core::dictionary::chords()
            .iter()
            .any(|known| known.name == chord)
        {
            self.edit_error = Some(format!("\"{chord}\" is not in the chord dictionary."));
            return;
        }
        let Some(analysis) = self.analysis.as_mut() else {
            return;
        };
        let Some(segment) = analysis.segments.get_mut(index) else {
            return;
        };
        if segment.chord == chord {
            self.editing_segment = None;
            return;
        }
        let old = std::mem::replace(&mut segment.chord, chord.to_string());
        self.undo_chords.push(ChordEdit { index, chord: old });
        self.editing_segment = None;
        self.edit_text.clear();
        self.edit_error = None;
        self.save_analysis();
        self.set_status("Chord corrected.");
    }

    /// Restore the chord replaced by the most recent correction.
    pub(crate) fn undo_chord_edit(&mut self) {
        let Some(edit) = self.undo_chords.pop() else {
            return;
        };
        let Some(analysis) = self.analysis.as_mut() else {
            return;
        };
        let Some(segment) = analysis.segments.get_mut(edit.index) else {
            return;
        };
        segment.chord = edit.chord.clone();
        self.save_analysis();
        self.set_status("Chord correction undone.");
    }

    /// Pick up files the Android picker copied after the app resumed.
    ///
    /// The check is throttled because it runs from inside a UI frame.
    pub(crate) fn scan_inbox_if_due(&mut self) {
        let due = self
            .inbox_scan_at
            .map(|at| at.elapsed() >= Duration::from_millis(1500))
            .unwrap_or(true);
        if !due {
            return;
        }
        self.inbox_scan_at = Some(Instant::now());
        let inbox = self.inbox();
        // Match the library scanner: `.part` files belong to an in-progress
        // download and must not be picked up as a finished import.
        let has_files = std::fs::read_dir(&inbox)
            .map(|entries| {
                entries.flatten().any(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    entry.path().is_file() && !name.starts_with('.') && !name.ends_with(".part")
                })
            })
            .unwrap_or(false);
        if has_files {
            self.scan_inbox();
        }
    }

    pub(crate) fn scan_inbox(&mut self) {
        let inbox = self.inbox();
        let before = self.entry_ids();
        let result = self
            .library
            .as_mut()
            .map(|library| library.scan_inbox(&inbox));
        match result {
            Some(Ok(0)) => self.set_status("The import inbox is empty."),
            Some(Ok(imported)) => {
                self.set_status(format!("Imported {imported} file(s)."));
                self.open_newest_import(&before);
            }
            Some(Err(err)) => self.set_status(format!("Inbox import failed: {err}")),
            None => self.set_status("Library is not available."),
        }
    }

    pub(crate) fn delete_entry(&mut self, id: &str) {
        let result = self.library.as_mut().map(|library| library.remove(id));
        match result {
            Some(Ok(())) => {
                if self.selected_id.as_deref() == Some(id) {
                    self.stop_playback();
                    self.selected_id = None;
                    self.analysis = None;
                    self.waveform.clear();
                    self.cursor_time = None;
                    self.editing_segment = None;
                    self.edit_text.clear();
                    self.edit_error = None;
                    self.undo_chords.clear();
                }
                self.confirm_delete = None;
                self.set_status("Song deleted.");
            }
            Some(Err(err)) => self.set_status(format!("Delete failed: {err}")),
            None => self.set_status("Library is not available."),
        }
    }

    pub(crate) fn inbox(&self) -> PathBuf {
        crate::android::inbox_path(&self.root)
    }

    pub(crate) fn go_back(&mut self) {
        self.stop_playback();
        self.screen = Screen::Library;
        self.confirm_delete = None;
    }

    pub(crate) fn draw(&mut self, ui: &mut egui::Ui) {
        // Android hands back to the activity rather than the window. The
        // activity asks whether there is a screen to leave, records the press
        // and wakes this loop. Close the chord sheet first, then leave the
        // song/settings screen; only a press on the library root lets the
        // activity finish.
        #[cfg(target_os = "android")]
        {
            let navigable = self.back_navigable();
            // Gesture back arrives through `nativeBack`; the 3-button back key
            // reaches the native input queue as BrowserBack instead.
            let back_key = ui.input(|input| input.key_pressed(egui::Key::BrowserBack));
            if navigable && (crate::android::take_back_press() || back_key) {
                if self.link_open {
                    self.link_open = false;
                } else if self.editing_segment.is_some() {
                    self.editing_segment = None;
                    self.edit_text.clear();
                    self.edit_error = None;
                } else {
                    self.go_back();
                }
                ui.ctx().request_repaint();
            }
        }
        self.refresh_insets();
        self.poll_jobs();
        #[cfg(target_os = "android")]
        self.poll_install();
        if self.updater.poll() {
            ui.ctx().request_repaint();
        }
        #[cfg(target_os = "android")]
        if self.install_rx.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        // A freshly downloaded APK is staged right away: the session copy is
        // what used to make tapping Install feel slow.
        if let Some(path) = self.updater.take_prepare_request() {
            #[cfg(target_os = "android")]
            if let Some(app) = self.android_app.as_ref() {
                crate::android::prepare_apk(app, &path);
            }
            #[cfg(not(target_os = "android"))]
            let _ = path;
        }
        if self.updater.is_checking() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        // The tuner listens only while its page is open, so the microphone is
        // released the moment the player leaves the tab.
        if self.screen == Screen::Tuner {
            self.tuner.tick(ui.ctx());
        } else {
            #[cfg(not(feature = "revert-to-old-design"))]
            self.tuner.leave();
            #[cfg(feature = "revert-to-old-design")]
            self.tuner.stop();
        }
        // One platform-clock read per frame at most; the rest is extrapolated.
        self.player.tick();
        if self.screen == Screen::Analysis {
            self.update_playhead();
        } else if self.player.is_playing() {
            self.stop_playback();
        }
        // egui only redraws on input, so a playing song has to ask for frames
        // of its own or the playhead and the timeline sit still.
        if self.player.is_playing() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else if self.is_busy() || self.waveform_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        let show_nav = matches!(
            self.screen,
            Screen::Library | Screen::Tuner | Screen::History
        );
        let left_margin = theme::edge_margin(self.insets.left);
        let right_margin = theme::edge_margin(self.insets.right);

        // Ground first: egui's own frame can otherwise show through around panels.
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::BG);

        if show_nav {
            egui::Panel::bottom("bottom_nav")
                .exact_size(theme::NAV_HEIGHT + self.insets.bottom)
                .show_separator_line(false)
                .frame(
                    egui::Frame::default()
                        .fill(theme::BG)
                        .inner_margin(egui::Margin {
                            left: left_margin,
                            right: right_margin,
                            top: 0,
                            bottom: self.insets.bottom as i8,
                        }),
                )
                .show(ui, |ui| ui::bottom_nav(self, ui));
        }

        // The song screen's header carries the title and source, so it gets a
        // little breathing room above it instead of sitting on the status bar.
        let app_bar_height = theme::APP_BAR
            + if self.screen == Screen::Analysis {
                14.0
            } else {
                0.0
            }
            + self.insets.top;
        // The tuner is a full-bleed page of its own: it draws its own header
        // where the app bar would sit, so the bar would only duplicate it.
        if self.screen != Screen::Tuner {
            egui::Panel::top("app_bar")
                .exact_size(app_bar_height)
                .show_separator_line(false)
                .frame(
                    egui::Frame::default()
                        .fill(theme::BG)
                        .inner_margin(egui::Margin {
                            left: left_margin,
                            right: right_margin,
                            top: self.insets.top as i8,
                            bottom: 0,
                        }),
                )
                .show(ui, |ui| ui::app_bar(self, ui));
        }

        // The tuner's meter runs edge to edge, so its page gets no gutter; the
        // screen insets are applied by the page itself.
        let tuner = self.screen == Screen::Tuner;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin {
                        left: if tuner { 0 } else { left_margin },
                        right: if tuner { 0 } else { right_margin },
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(ui, |ui| {
                let id = match self.screen {
                    Screen::Library => "library_scroll",
                    Screen::Analysis => "analysis_scroll",
                    Screen::Tuner => "tuner_scroll",
                    Screen::History => "history_scroll",
                };
                // The home page is one fixed page: it never scrolls as a
                // whole, so the title and import card stay put and the song
                // list is bounded to the space that is left.
                if self.screen == Screen::Library {
                    theme::centered(ui, |ui| ui::library::show(self, ui));
                    return;
                }
                // The tuner is one fixed page that fills the screen between
                // the status bar and the navigation, exactly as designed.
                if self.screen == Screen::Tuner {
                    ui.set_min_height(ui.available_height());
                    egui::ScrollArea::vertical()
                        .id_salt(id)
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                        )
                        .show(ui, |ui| ui::tuner::show(self, ui));
                    return;
                }
                // The landing page replays its entrance on the next visit.
                ui::library::reset_intro(ui.ctx());
                egui::ScrollArea::vertical()
                    .id_salt(id)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        theme::centered(ui, |ui| match self.screen {
                            Screen::Analysis => ui::analysis::show(self, ui),
                            Screen::Tuner => ui::tuner::show(self, ui),
                            Screen::History => ui::library::history_page(self, ui),
                            Screen::Library => {}
                        });
                        // The song page is designed to end inside one screen;
                        // the tuner keeps its needle centred on the page.
                        ui.add_space(if self.screen == Screen::Analysis {
                            8.0
                        } else {
                            24.0
                        });
                    });
            });

        // Floating above everything, clear of the navigation: the update card
        // must never shrink the page or cover a tap.
        ui::update_popup(self, ui);

        // Declare the new state only after the frame has drawn it: a screen
        // opened inside this frame (a selected song) must answer back before
        // the activity would finish on the next press.
        #[cfg(target_os = "android")]
        crate::android::set_back_navigable(self.back_navigable());
    }

    /// Open Android's installer for the downloaded APK.
    pub(crate) fn install_update(&mut self) {
        let Some(path) = self.updater.apk_path().map(Path::to_path_buf) else {
            self.updater
                .set_notice("The update has not finished downloading.");
            return;
        };
        #[cfg(target_os = "android")]
        {
            // The Java call only starts the installer; it is answered on the
            // update card's next frame, so a tap never blocks the UI.
            if self.install_rx.is_some() {
                return;
            }
            let Some(app) = self.android_app.as_ref() else {
                self.updater.set_notice("Android is not available.");
                return;
            };
            match crate::android::install_apk(app, &path) {
                Ok(receiver) => {
                    self.install_rx = Some(receiver);
                    self.updater.set_notice("Opening the Android installer…");
                }
                Err(reason) => self.updater.set_notice(reason),
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = path;
            self.updater
                .set_notice("Installing is only available in the Android build.");
        }
    }

    /// Collect the installer's answer without waiting for it. `permission`
    /// means Android needs the "install unknown apps" toggle first.
    #[cfg(target_os = "android")]
    fn poll_install(&mut self) {
        let Some(receiver) = &self.install_rx else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(())) => self.install_rx = None,
            Ok(Err(reason)) => {
                self.install_rx = None;
                if reason == "permission" {
                    self.updater
                        .set_notice("Allow installs from Chording, then tap Install again.");
                } else {
                    self.updater.set_notice(reason);
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.install_rx = None;
                self.updater
                    .set_notice("The installer did not respond. Tap Install again.");
            }
        }
    }

    /// Whether a back press can leave something inside the app.
    #[cfg(target_os = "android")]
    fn back_navigable(&self) -> bool {
        self.link_open
            || self.editing_segment.is_some()
            || self.screen != Screen::Library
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

pub(crate) fn format_time(seconds: f32) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Id of the last entry added since `before`, or `None` when nothing is new.
/// The library keeps entries in import order, so `created` breaks ties.
pub(crate) fn newest_import(library: Option<&Library>, before: &[String]) -> Option<String> {
    library?
        .entries()
        .iter()
        .filter(|entry| !before.contains(&entry.id))
        .max_by_key(|entry| entry.created)
        .map(|entry| entry.id.clone())
}

pub(crate) fn waveform_preview(path: &Path) -> Vec<f32> {
    match chordai_core::audio::decode_trimmed(path) {
        Ok((audio, _)) => waveform_from_samples(&audio.samples),
        Err(_) => Vec::new(),
    }
}

fn waveform_from_samples(samples: &[f32]) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let seconds = samples.len() as f32 / chordai_core::audio::TARGET_SAMPLE_RATE as f32;
    // About twenty buckets per second so the bars follow the song instead of
    // repeating one bucket across several bars.
    let columns = (seconds * 20.0).round().clamp(100.0, 12_000.0) as usize;
    let bucket = (samples.len() / columns).max(1);
    // RMS follows loudness. Peak samples saturate on mastered tracks and
    // make every bar the same height.
    let mut levels: Vec<f32> = samples
        .chunks(bucket)
        .map(|chunk| {
            let sum: f32 = chunk.iter().map(|sample| sample * sample).sum();
            (sum / chunk.len() as f32).sqrt()
        })
        .collect();
    // Scale to the song's own loud range so quiet parts stay visible and
    // loud parts do not all hit the ceiling.
    let mut sorted = levels.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let percentile = sorted[((sorted.len() as f32 * 0.95) as usize).min(sorted.len() - 1)];
    let ceiling = (percentile * 1.08).max(1.0e-4);
    for level in &mut levels {
        let normalized = (*level / ceiling).clamp(0.0, 1.0);
        // Expand the contrast so loud and quiet passages look different
        // instead of most bars sitting near the same height.
        *level = normalized.powf(1.5);
    }
    levels
}

impl eframe::App for ChordaiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chordai_core::theory::ChordSegment;

    #[test]
    fn import_progress_spans_the_download_and_the_analysis() {
        let now = Instant::now();
        let mut flow = ImportFlow {
            video_id: "v".to_string(),
            title: "Song".to_string(),
            received: 5_000_000,
            total: Some(10_000_000),
            phase: ImportPhase::Downloading,
            phase_at: now,
            error: None,
        };
        // Half the bytes is 40% of the whole job: the fetch is four fifths.
        assert!((flow.progress() - 0.4).abs() < 1.0e-4);
        flow.received = 10_000_000;
        assert!((flow.progress() - 0.8).abs() < 1.0e-4);
        // The analysis carries the same bar on from there rather than
        // resetting it, and settles just short of the end until it lands.
        flow.phase = ImportPhase::Analysing;
        flow.phase_at = now - Duration::from_secs(60);
        let analysing = flow.progress();
        assert!(analysing > 0.8 && analysing < 0.98, "got {analysing}");
    }

    #[test]
    fn a_new_import_opens_the_last_added_song() {
        let root = std::env::temp_dir().join(format!(
            "chordai-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&root).expect("library dir");
        std::fs::write(root.join("first.mp3"), b"RIFF").expect("first source");
        std::fs::write(root.join("last.mp3"), b"RIFF").expect("last source");
        let mut app = ChordaiApp::with_root(root.clone(), Insets::default());
        let first = app
            .library
            .as_mut()
            .expect("library")
            .add("First", &root.join("first.mp3"), "local")
            .expect("first entry");
        let last = app
            .library
            .as_mut()
            .expect("library")
            .add("Last", &root.join("last.mp3"), "local")
            .expect("last entry");

        assert_eq!(newest_import(app.library.as_ref(), &[]), Some(last.clone()));
        assert_eq!(
            newest_import(app.library.as_ref(), std::slice::from_ref(&first)),
            Some(last.clone())
        );
        assert_eq!(
            newest_import(app.library.as_ref(), &[first.clone(), last.clone()]),
            None
        );

        app.open_newest_import(&[first]);
        assert_eq!(app.selected_id.as_deref(), Some(last.as_str()));
        assert_eq!(app.screen, Screen::Analysis);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cached_analysis_from_an_older_detector_is_discarded() {
        let root = std::env::temp_dir().join(format!(
            "chordai-revision-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&root).expect("library dir");
        std::fs::write(root.join("song.mp3"), b"RIFF").expect("song source");
        let mut app = ChordaiApp::with_root(root.clone(), Insets::default());
        let id = app
            .library
            .as_mut()
            .expect("library")
            .add("Song", &root.join("song.mp3"), "local")
            .expect("entry");
        let stored = Analysis {
            segments: vec![ChordSegment {
                start: 0.0,
                end: 10.0,
                chord: "C".into(),
                confidence: 0.9,
            }],
            complexity: ChordComplexity::Precise,
            revision: ANALYSIS_REVISION - 1,
            duration: 10.0,
            ..Default::default()
        };
        app.library
            .as_mut()
            .expect("library")
            .set_analysis(&id, &stored)
            .expect("cached analysis");

        app.select_entry(&id);
        assert!(
            app.analysis.is_none(),
            "a timeline from an older detector must be re-analysed, not shown"
        );
        assert!(
            app.jobs
                .iter()
                .any(|job| matches!(job, Job::Analyse { .. })),
            "opening a stale song must start an analysis"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn jogging_a_paused_song_only_moves_the_playhead() {
        let root = std::env::temp_dir().join(format!(
            "chordai-jog-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&root).expect("library dir");
        let mut app = ChordaiApp::with_root(root.clone(), Insets::default());

        app.jog_playback(12.5, 1.8);
        assert_eq!(app.cursor_time, Some(12.5));
        assert!(!app.jogging, "a paused song has no audio to jog");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_chord_correction_persists_and_can_be_undone() {
        let root = std::env::temp_dir().join(format!(
            "chordai-edit-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&root).expect("library dir");
        std::fs::write(root.join("song.mp3"), b"RIFF").expect("song source");
        let mut app = ChordaiApp::with_root(root.clone(), Insets::default());
        let id = app
            .library
            .as_mut()
            .expect("library")
            .add("Song", &root.join("song.mp3"), "local")
            .expect("entry");
        app.selected_id = Some(id.clone());
        app.analysis = Some(Analysis {
            segments: vec![
                ChordSegment {
                    start: 0.0,
                    end: 12.0,
                    chord: "C".into(),
                    confidence: 0.9,
                },
                ChordSegment {
                    start: 12.0,
                    end: 24.0,
                    chord: "G".into(),
                    confidence: 0.8,
                },
            ],
            key: Some("C".into()),
            bpm: Some(90.0),
            beat_phase: Some(0.0),
            complexity: ChordComplexity::Basic,
            revision: ANALYSIS_REVISION,
            transpose: 2,
            capo: 1,
            bpm_offset: 0,
            trim_start: 0.0,
            duration: 24.0,
        });
        app.save_analysis();

        app.begin_chord_edit(0);
        assert_eq!(app.edit_text, "C");
        app.apply_chord_edit(0, "D");
        assert_eq!(app.analysis.as_ref().unwrap().segments[0].chord, "D");
        assert_eq!(app.undo_chords.len(), 1);
        assert!(app.editing_segment.is_none());

        let mut reopened = ChordaiApp::with_root(root.clone(), Insets::default());
        reopened.select_entry(&id);
        let stored = reopened.analysis.as_ref().expect("stored analysis");
        assert_eq!(stored.segments[0].chord, "D");
        assert_eq!(stored.transpose, 2);
        assert_eq!(stored.capo, 1);

        app.undo_chord_edit();
        assert_eq!(app.analysis.as_ref().unwrap().segments[0].chord, "C");
        let mut reopened = ChordaiApp::with_root(root.clone(), Insets::default());
        reopened.select_entry(&id);
        assert_eq!(
            reopened.analysis.as_ref().unwrap().segments[0].chord,
            "C",
            "undo must be written back, not only shown"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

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

    #[cfg(not(target_os = "android"))]
    #[test]
    fn every_screen_renders_without_panicking() {
        use std::time::{SystemTime, UNIX_EPOCH};

        use eframe::egui::{self, Pos2, Rect, Vec2};

        let root = std::env::temp_dir().join(format!(
            "chordai-ui-smoke-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&root).expect("create test library");
        let seed = root.join("seed.wav");
        std::fs::write(&seed, b"RIFF").expect("seed file");

        let mut app = ChordaiApp::with_root(root.clone(), Insets::default());
        let id = app
            .library
            .as_mut()
            .expect("library opens")
            .add("Test song", &seed, "local")
            .expect("entry is copied");

        let ctx = egui::Context::default();
        crate::ui::theme::install(&ctx);
        let draw = |app: &mut ChordaiApp| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 780.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.draw(ui));
            output.textures_delta.clear();
        };

        draw(&mut app);
        assert_eq!(app.library.as_ref().unwrap().entries().len(), 1);

        app.screen = Screen::Tuner;
        draw(&mut app);

        app.screen = Screen::History;
        draw(&mut app);

        app.selected_id = Some(id);
        app.analysis = Some(Analysis {
            segments: vec![
                ChordSegment {
                    start: 0.0,
                    end: 12.0,
                    chord: "C".into(),
                    confidence: 0.9,
                },
                ChordSegment {
                    start: 12.0,
                    end: 24.0,
                    chord: "Am".into(),
                    confidence: 0.72,
                },
                ChordSegment {
                    start: 24.0,
                    end: 40.0,
                    chord: "F".into(),
                    confidence: 0.65,
                },
                ChordSegment {
                    start: 40.0,
                    end: 180.0,
                    chord: "G".into(),
                    confidence: 0.8,
                },
            ],
            key: Some("C".into()),
            bpm: Some(98.0),
            beat_phase: Some(0.0),
            complexity: ChordComplexity::Precise,
            revision: ANALYSIS_REVISION,
            transpose: 0,
            capo: 0,
            bpm_offset: 0,
            trim_start: 0.0,
            duration: 180.0,
        });
        app.waveform = (0..600)
            .map(|index| ((index as f32) * 0.11).sin().abs())
            .collect();
        app.cursor_time = Some(42.0);
        app.screen = Screen::Analysis;
        draw(&mut app);
        draw(&mut app);

        // The chord editor and the practice view are separate surfaces; both
        // must lay out without a panic on the phone-sized viewport.
        if let Some(analysis) = app.analysis.as_mut() {
            analysis.transpose = 3;
            analysis.capo = 2;
        }
        draw(&mut app);
        app.editing_segment = Some(1);
        app.edit_text = "D".to_string();
        draw(&mut app);

        let _ = std::fs::remove_dir_all(&root);
    }
}
