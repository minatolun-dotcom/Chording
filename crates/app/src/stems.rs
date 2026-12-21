//! Runs stem separation on a background thread and reports its progress.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use chordai_core::stems;

/// Which part of the job is running. Each phase reports its own 0..1 share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StemsPhase {
    DownloadingModel,
    Preparing,
    Separating,
}

/// Quality and speed choice for the next separation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StemsQuality {
    Standard,
    High,
    Karaoke,
}

impl Default for StemsQuality {
    fn default() -> Self {
        Self::High
    }
}

impl StemsQuality {
    pub fn shifts(self) -> u32 {
        match self {
            Self::Standard | Self::Karaoke => 1,
            Self::High => 2,
        }
    }

    pub fn is_karaoke(self) -> bool {
        self == Self::Karaoke
    }
}

/// CPU threads for the small Karaoke model.
pub fn karaoke_threads_for_ram_kb(total_kb: u64) -> u32 {
    if total_kb >= 6_500_000 {
        4
    } else if total_kb >= 5_000_000 {
        2
    } else {
        1
    }
}

/// What the worker thread reports back to the UI.
#[derive(Debug)]
pub enum StemsEvent {
    Progress { phase: StemsPhase, fraction: f32 },
    Done(Result<(), String>),
}

/// Folder holding one song's stems and its mix settings.
pub fn stems_dir(root: &Path, id: &str) -> PathBuf {
    root.join("stems").join(id)
}

/// Delete a song's stems if they exist. Missing is fine.
pub fn remove_stems(root: &Path, id: &str) -> Result<(), String> {
    let dir = stems_dir(root, id);
    if dir.is_dir() {
        std::fs::remove_dir_all(&dir).map_err(|err| format!("Could not remove the stems: {err}"))
    } else {
        Ok(())
    }
}

/// Parallel segments by total phone RAM. The engine keeps each segment to
/// about 0.6 GB; more segments keep the GPU and CPU busy together.
pub fn threads_for_ram_kb(total_kb: u64) -> u32 {
    if total_kb >= 11_000_000 {
        6
    } else if total_kb >= 6_500_000 {
        5
    } else if total_kb >= 5_000_000 {
        2
    } else {
        1
    }
}

/// Total RAM in kB from `/proc/meminfo`, when readable.
pub fn total_ram_kb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb);
        }
    }
    None
}

/// Start the download/prepare/separate job on a worker thread.
pub fn start(
    root: PathBuf,
    song_id: String,
    audio: PathBuf,
    sender: Sender<StemsEvent>,
    quality: StemsQuality,
    cancel: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let result = run(&root, &song_id, &audio, &sender, quality, &cancel);
        let _ = sender.send(StemsEvent::Done(result));
    });
}

fn cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

fn send_progress(sender: &Sender<StemsEvent>, phase: StemsPhase, fraction: f32) {
    let _ = sender.send(StemsEvent::Progress {
        phase,
        fraction: fraction.clamp(0.0, 1.0),
    });
}

fn run(
    root: &Path,
    song_id: &str,
    audio: &Path,
    sender: &Sender<StemsEvent>,
    quality: StemsQuality,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if cancelled(cancel) {
        return Err("Cancelled".to_string());
    }
    let temp = root.join("stems").join(format!(".tmp-{song_id}"));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp)
        .map_err(|err| format!("Could not prepare the stems folder: {err}"))?;
    let result = run_inner(root, song_id, audio, &temp, sender, quality, cancel);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    result
}

fn run_inner(
    root: &Path,
    song_id: &str,
    audio: &Path,
    temp: &Path,
    sender: &Sender<StemsEvent>,
    quality: StemsQuality,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let karaoke = quality.is_karaoke();
    send_progress(sender, StemsPhase::DownloadingModel, 0.0);
    let model: Option<stems::KaraokeModel> = if karaoke {
        Some(stems::ensure_karaoke_model(
            &root.join("models"),
            &mut |received, total| {
                let fraction = match total.filter(|total| *total > 0) {
                    Some(total) => (received as f32 / total as f32).clamp(0.0, 1.0),
                    None => 0.0,
                };
                send_progress(sender, StemsPhase::DownloadingModel, fraction);
            },
            cancel,
        )?)
    } else {
        let path = stems::ensure_model(
            &root.join("models"),
            &mut |received, total| {
                let fraction = match total.filter(|total| *total > 0) {
                    Some(total) => (received as f32 / total as f32).clamp(0.0, 1.0),
                    None => 0.0,
                };
                send_progress(sender, StemsPhase::DownloadingModel, fraction);
            },
            cancel,
        )?;
        if cancelled(cancel) {
            return Err("Cancelled".to_string());
        }
        crate::stems_engine::load_model(&path)?;
        None
    };
    if cancelled(cancel) {
        return Err("Cancelled".to_string());
    }

    send_progress(sender, StemsPhase::Preparing, 0.0);
    let raw = temp.join("input.raw");
    let prepared = temp.join("prepared.raw");
    let rate = chordai_core::audio::decode_stereo_raw(audio, &raw)
        .map_err(|err| format!("Could not decode audio: {err}"))?;
    if cancelled(cancel) {
        return Err("Cancelled".to_string());
    }
    crate::stems_engine::prepare_input(&raw, rate, 2, &prepared, &mut |fraction, _| {
        send_progress(sender, StemsPhase::Preparing, fraction);
        !cancelled(cancel)
    })?;
    let _ = std::fs::remove_file(&raw);
    if cancelled(cancel) {
        return Err("Cancelled".to_string());
    }

    send_progress(sender, StemsPhase::Separating, 0.0);
    let out = temp.join("out");
    std::fs::create_dir_all(&out)
        .map_err(|err| format!("Could not prepare the stems folder: {err}"))?;
    if karaoke {
        let model = model
            .as_ref()
            .ok_or_else(|| "The karaoke model paths are missing.".to_string())?;
        let threads = karaoke_threads_for_ram_kb(total_ram_kb().unwrap_or(0));
        let frames = crate::stems_engine::separate_karaoke(
            &model.vocals,
            &model.accompaniment,
            &prepared,
            &out.join("vocals.wav"),
            &out.join("other.wav"),
            threads,
            &mut |fraction, _| {
                send_progress(sender, StemsPhase::Separating, fraction);
                !cancelled(cancel)
            },
        )?;
        let _ = std::fs::remove_file(&prepared);
        if cancelled(cancel) {
            return Err("Cancelled".to_string());
        }
        for name in ["drums", "bass", "guitar", "piano"] {
            stems::write_silence_wav(&out.join(format!("{name}.wav")), frames)?;
        }
        stems::mark_karaoke(&out)?;
    } else {
        let threads = threads_for_ram_kb(total_ram_kb().unwrap_or(0));
        let was_cancelled = crate::stems_engine::separate(
            &prepared,
            &out,
            threads,
            quality.shifts(),
            true,
            &mut |fraction, _| {
                send_progress(sender, StemsPhase::Separating, fraction);
                !cancelled(cancel)
            },
        )?;
        let _ = std::fs::remove_file(&prepared);
        if was_cancelled || cancelled(cancel) {
            return Err("Cancelled".to_string());
        }
    }
    if !stems::stems_ready(&out) {
        return Err("The engine did not write all stem files.".to_string());
    }
    let final_dir = stems_dir(root, song_id);
    if final_dir.exists() {
        std::fs::remove_dir_all(&final_dir)
            .map_err(|err| format!("Could not replace the old stems: {err}"))?;
    }
    std::fs::rename(&out, &final_dir).map_err(|err| format!("Could not save the stems: {err}"))?;
    let _ = std::fs::remove_dir_all(temp);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    fn temp_root(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("chordai-app-stems-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn segments_follow_ram() {
        assert_eq!(threads_for_ram_kb(4_000_000), 1);
        assert_eq!(threads_for_ram_kb(5_500_000), 2);
        assert_eq!(threads_for_ram_kb(8_000_000), 5);
        assert_eq!(threads_for_ram_kb(12_000_000), 6);
        assert_eq!(karaoke_threads_for_ram_kb(4_000_000), 1);
        assert_eq!(karaoke_threads_for_ram_kb(5_500_000), 2);
        assert_eq!(karaoke_threads_for_ram_kb(8_000_000), 4);
    }

    #[test]
    fn removed_stems_are_gone_and_missing_is_ok() {
        let root = temp_root("remove");
        let dir = stems_dir(&root, "song1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("drums.wav"), b"x").unwrap();
        remove_stems(&root, "song1").unwrap();
        assert!(!dir.exists());
        remove_stems(&root, "song1").unwrap();
    }

    #[test]
    fn pre_cancelled_job_reports_error_and_leaves_no_temp() {
        let root = temp_root("cancel");
        let audio = root.join("audio.wav");
        std::fs::write(&audio, b"not really audio").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(true));
        start(
            root.clone(),
            "s1".into(),
            audio,
            tx,
            StemsQuality::Standard,
            cancel,
        );
        let event = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        match event {
            StemsEvent::Done(Err(msg)) => {
                assert!(msg.to_lowercase().contains("cancel"), "message was {msg}")
            }
            other => panic!("unexpected event: {other:?}"),
        }
        assert!(!root.join("stems/.tmp-s1").exists());
    }

    #[test]
    fn total_ram_is_readable_or_absent() {
        if let Some(kb) = total_ram_kb() {
            assert!(kb > 100_000, "ram {kb} kB");
        }
    }
}
