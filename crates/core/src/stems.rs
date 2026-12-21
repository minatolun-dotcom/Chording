//! Shared stem-separation data: the pinned model, the stem names and the
//! per-song mix settings. The actual separation happens in the app's C++
//! engine; this module only holds what both the engine job and the UI agree on.

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Engine output order, which is also the order of the files on disk.
pub const STEM_NAMES: [&str; 6] = ["drums", "bass", "other", "vocals", "guitar", "piano"];

/// File name of the Demucs v4.1.0 `htdemucs_6s` weights (MIT).
pub const MODEL_FILE: &str = "htdemucs_6s.safetensors";
/// Pinned Hugging Face URL for the weights.
pub const MODEL_URL: &str = "https://huggingface.co/adefossez/HTDemucs-6s/resolve/3c5ee475be622df764938de97e4281a7b07ffa58/5c90dfd2.safetensors";
/// SHA-256 of the weights, published beside the download link.
pub const MODEL_SHA256: &str = "d2a1745f0744721f6b8ca5bf469b67c651ea5ed1b52998cab033b2158609d411";
/// Size of the weights in bytes.
pub const MODEL_BYTES: u64 = 54_885_744;

/// Two-stem Spleeter model used by the fast Karaoke mode (MIT, Deezer).
/// ONNX files are pinned from sherpa-onnx's fp16 conversion.
pub const KARAOKE_VOCALS_FILE: &str = "vocals.fp16.onnx";
pub const KARAOKE_ACCOMPANIMENT_FILE: &str = "accompaniment.fp16.onnx";
pub const KARAOKE_VOCALS_URL: &str = "https://huggingface.co/csukuangfj/sherpa-onnx-spleeter-2stems-fp16/resolve/93ba771920ade509f8cbd6825b1a90856c797e08/vocals.fp16.onnx";
pub const KARAOKE_ACCOMPANIMENT_URL: &str = "https://huggingface.co/csukuangfj/sherpa-onnx-spleeter-2stems-fp16/resolve/93ba771920ade509f8cbd6825b1a90856c797e08/accompaniment.fp16.onnx";
pub const KARAOKE_VOCALS_SHA256: &str = "24cef84aedcd1fe87c0b743ef3370ad34dc1fabf6c9014d6128a75a538c7b668";
pub const KARAOKE_ACCOMPANIMENT_SHA256: &str = "d14cea55793cc531a5875f5f4da08207d1c5ab9292e8e0099a104eecb014fcc0";
pub const KARAOKE_VOCALS_BYTES: u64 = 19_681_017;
pub const KARAOKE_ACCOMPANIMENT_BYTES: u64 = 19_681_024;
pub const KARAOKE_MODEL_BYTES: u64 = KARAOKE_VOCALS_BYTES + KARAOKE_ACCOMPANIMENT_BYTES;
/// Empty file written beside karaoke stems so the UI knows they have 2 tracks.
pub const KARAOKE_MARKER: &str = "karaoke";

/// Paths of the two Spleeter ONNX files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KaraokeModel {
    pub vocals: PathBuf,
    pub accompaniment: PathBuf,
}

/// SHA-256 of a file as lowercase hex.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|err| format!("Could not read the file: {err}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|err| format!("Could not read the file: {err}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Keep the weights in `models_dir`, downloading them from the pinned URL when
/// needed. Existing weights are checked by hash; a bad file is fetched again.
pub fn ensure_model(
    models_dir: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    ensure_model_with(MODEL_URL, models_dir, MODEL_SHA256, progress, cancel)
}

/// [`ensure_model`] with the URL and expected hash as parameters, so tests can
/// point it at a local server.
pub fn ensure_model_with(
    url: &str,
    models_dir: &Path,
    expected_sha: &str,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    ensure_model_file_with(
        MODEL_FILE,
        url,
        models_dir,
        expected_sha,
        progress,
        cancel,
    )
}

/// Download and check both Spleeter ONNX files for Karaoke mode.
pub fn ensure_karaoke_model(
    models_dir: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<KaraokeModel, String> {
    let dir = models_dir.join("spleeter-2stems-fp16");
    let mut first_progress = |received: u64, _total: Option<u64>| {
        progress(received.min(KARAOKE_VOCALS_BYTES), Some(KARAOKE_MODEL_BYTES));
    };
    let vocals = ensure_model_file_with(
        KARAOKE_VOCALS_FILE,
        KARAOKE_VOCALS_URL,
        &dir,
        KARAOKE_VOCALS_SHA256,
        &mut first_progress,
        cancel,
    )?;
    let mut second_progress = |received: u64, _total: Option<u64>| {
        progress(
            KARAOKE_VOCALS_BYTES + received.min(KARAOKE_ACCOMPANIMENT_BYTES),
            Some(KARAOKE_MODEL_BYTES),
        );
    };
    let accompaniment = ensure_model_file_with(
        KARAOKE_ACCOMPANIMENT_FILE,
        KARAOKE_ACCOMPANIMENT_URL,
        &dir,
        KARAOKE_ACCOMPANIMENT_SHA256,
        &mut second_progress,
        cancel,
    )?;
    Ok(KaraokeModel {
        vocals,
        accompaniment,
    })
}

/// Download and check one model file in `models_dir`.
pub fn ensure_model_file_with(
    file_name: &str,
    url: &str,
    models_dir: &Path,
    expected_sha: &str,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(models_dir)
        .map_err(|err| format!("Could not create the models folder: {err}"))?;
    let final_path = models_dir.join(file_name);
    if final_path.is_file() {
        if sha256_file(&final_path).ok().as_deref() == Some(expected_sha) {
            return Ok(final_path);
        }
        let _ = std::fs::remove_file(&final_path);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".to_string());
    }

    let part_path = models_dir.join(format!("{file_name}.part"));
    let client = reqwest::blocking::Client::builder()
        .build()
        .map_err(|err| format!("Could not start the model download: {err}"))?;
    let mut response = client
        .get(url)
        .send()
        .map_err(|err| format!("Could not download the stems model: {err}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "Could not download the stems model: server said {}.",
            response.status()
        ));
    }
    let total = response.content_length();
    let mut file =
        File::create(&part_path).map_err(|err| format!("Could not save the stems model: {err}"))?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    let outcome = (|| -> Result<(), String> {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".to_string());
            }
            let read = response
                .read(&mut buffer)
                .map_err(|err| format!("Could not download the stems model: {err}"))?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read])
                .map_err(|err| format!("Could not save the stems model: {err}"))?;
            hasher.update(&buffer[..read]);
            received += read as u64;
            progress(received, total);
        }
        Ok(())
    })();
    drop(file);
    if let Err(err) = outcome {
        let _ = std::fs::remove_file(&part_path);
        return Err(err);
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected_sha {
        let _ = std::fs::remove_file(&part_path);
        return Err("The stems model download was incomplete or damaged. Try again.".to_string());
    }
    if let Err(err) = std::fs::rename(&part_path, &final_path) {
        let _ = std::fs::remove_file(&part_path);
        return Err(format!("Could not save the stems model: {err}"));
    }
    Ok(final_path)
}

/// Per-song stem mix in engine order of [`STEM_NAMES`]. Stored as `mix.json`
/// beside the WAV files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StemMix {
    pub muted: [bool; 6],
    pub solo: Option<usize>,
    pub volumes: [f32; 6],
    pub enabled: bool,
}

impl Default for StemMix {
    fn default() -> Self {
        Self {
            muted: [false; 6],
            solo: None,
            volumes: [1.0; 6],
            enabled: false,
        }
    }
}

const MIX_FILE: &str = "mix.json";

/// True when all six stem files are present.
pub fn stems_ready(stems_dir: &Path) -> bool {
    STEM_NAMES
        .iter()
        .all(|name| stems_dir.join(format!("{name}.wav")).is_file())
}

/// True when the stems came from the two-stem Karaoke model.
pub fn is_karaoke(stems_dir: &Path) -> bool {
    stems_dir.join(KARAOKE_MARKER).is_file()
}

/// Mark a stems folder as a karaoke split (vocals and instrumental only).
pub fn mark_karaoke(stems_dir: &Path) -> Result<(), String> {
    std::fs::write(stems_dir.join(KARAOKE_MARKER), b"1")
        .map_err(|err| format!("Could not save the karaoke marker: {err}"))
}

/// Read the saved mix, or defaults when there is none or it is unreadable.
pub fn load_mix(stems_dir: &Path) -> StemMix {
    std::fs::read_to_string(stems_dir.join(MIX_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<StemMix>(&text).ok())
        .unwrap_or_default()
}

/// Write the mix beside the stems so it survives reopening the song.
pub fn save_mix(stems_dir: &Path, mix: &StemMix) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(mix).map_err(|err| err.to_string())?;
    let path = stems_dir.join(MIX_FILE);
    let temporary = stems_dir.join(format!("{MIX_FILE}.tmp"));
    std::fs::write(&temporary, json).map_err(|err| err.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|err| err.to_string())
}

/// Read a 16-bit stereo 44.1 kHz PCM WAV into interleaved samples.
fn read_pcm16_stereo(path: &Path) -> Result<Vec<i16>, String> {
    let bytes =
        std::fs::read(path).map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(format!("{} is not a WAV file.", path.display()));
    }
    let mut offset = 12usize;
    let mut data: Option<(usize, usize)> = None;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let body = offset + 8;
        if id == b"fmt " {
            if size < 16 || body + 16 > bytes.len() {
                return Err(format!("{} has a bad format chunk.", path.display()));
            }
            let format = u16::from_le_bytes(bytes[body..body + 2].try_into().unwrap());
            let channels = u16::from_le_bytes(bytes[body + 2..body + 4].try_into().unwrap());
            let rate = u32::from_le_bytes(bytes[body + 4..body + 8].try_into().unwrap());
            let bits = u16::from_le_bytes(bytes[body + 14..body + 16].try_into().unwrap());
            if format != 1 || channels != 2 || rate != 44_100 || bits != 16 {
                return Err(format!(
                    "{} is not 16-bit stereo 44.1 kHz PCM.",
                    path.display()
                ));
            }
        } else if id == b"data" {
            let end = (body + size).min(bytes.len());
            data = Some((body, end));
        }
        offset = body + size + (size & 1);
    }
    let (start, end) = data.ok_or_else(|| format!("{} has no audio data.", path.display()))?;
    let chunk = &bytes[start..end];
    if chunk.len() % 4 != 0 {
        return Err(format!("{} has a partial stereo frame.", path.display()));
    }
    Ok(chunk
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect())
}

/// Write interleaved samples as a 16-bit stereo 44.1 kHz PCM WAV.
fn write_pcm16_stereo(path: &Path, samples: &[i16]) -> Result<(), String> {
    let data_len = (samples.len() * 2) as u32;
    let file =
        File::create(path).map_err(|err| format!("Could not write {}: {err}", path.display()))?;
    let mut out = BufWriter::new(file);
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(36 + data_len).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&2u16.to_le_bytes());
    header.extend_from_slice(&44_100u32.to_le_bytes());
    header.extend_from_slice(&176_400u32.to_le_bytes());
    header.extend_from_slice(&4u16.to_le_bytes());
    header.extend_from_slice(&16u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_len.to_le_bytes());
    out.write_all(&header).map_err(|err| err.to_string())?;
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    out.write_all(&bytes).map_err(|err| err.to_string())?;
    out.flush().map_err(|err| err.to_string())
}

/// Write planar stereo float samples as a 16-bit stereo 44.1 kHz PCM WAV.
pub fn write_stereo_wav_planar(
    path: &Path,
    left: &[f32],
    right: &[f32],
) -> Result<(), String> {
    let frames = left.len().min(right.len());
    let data_len = (frames * 4) as u32;
    let file =
        File::create(path).map_err(|err| format!("Could not write {}: {err}", path.display()))?;
    let mut out = BufWriter::new(file);
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(36 + data_len).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&2u16.to_le_bytes());
    header.extend_from_slice(&44_100u32.to_le_bytes());
    header.extend_from_slice(&176_400u32.to_le_bytes());
    header.extend_from_slice(&4u16.to_le_bytes());
    header.extend_from_slice(&16u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_len.to_le_bytes());
    out.write_all(&header).map_err(|err| err.to_string())?;
    let mut buffer = Vec::with_capacity(8192 * 4);
    for start in (0..frames).step_by(8192) {
        buffer.clear();
        let end = (start + 8192).min(frames);
        for index in start..end {
            let l = (left[index].clamp(-1.0, 1.0) * 32767.0).round() as i16;
            let r = (right[index].clamp(-1.0, 1.0) * 32767.0).round() as i16;
            buffer.extend_from_slice(&l.to_le_bytes());
            buffer.extend_from_slice(&r.to_le_bytes());
        }
        out.write_all(&buffer).map_err(|err| err.to_string())?;
    }
    out.flush().map_err(|err| err.to_string())
}

/// Write a silent 16-bit stereo 44.1 kHz PCM WAV with `frames` frames.
pub fn write_silence_wav(path: &Path, frames: usize) -> Result<(), String> {
    let data_len = (frames * 4) as u32;
    let file =
        File::create(path).map_err(|err| format!("Could not write {}: {err}", path.display()))?;
    let mut out = BufWriter::new(file);
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(36 + data_len).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&2u16.to_le_bytes());
    header.extend_from_slice(&44_100u32.to_le_bytes());
    header.extend_from_slice(&176_400u32.to_le_bytes());
    header.extend_from_slice(&4u16.to_le_bytes());
    header.extend_from_slice(&16u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_len.to_le_bytes());
    out.write_all(&header).map_err(|err| err.to_string())?;
    let zeros = vec![0u8; 64 * 1024];
    let mut left_bytes = frames * 4;
    while left_bytes > 0 {
        let take = left_bytes.min(zeros.len());
        out.write_all(&zeros[..take]).map_err(|err| err.to_string())?;
        left_bytes -= take;
    }
    out.flush().map_err(|err| err.to_string())
}

/// Mix the six stems with the given gains into one WAV (used by the desktop
/// preview path; Android mixes in real time in `StemPlayer`).
pub fn mix_stems_to_wav(stems_dir: &Path, gains: &[f32; 6], out: &Path) -> Result<(), String> {
    let mut tracks: Vec<Vec<i16>> = Vec::with_capacity(6);
    for name in STEM_NAMES {
        let samples = read_pcm16_stereo(&stems_dir.join(format!("{name}.wav")))?;
        if let Some(first) = tracks.first()
            && samples.len() != first.len()
        {
            return Err("Stem lengths do not match.".to_string());
        }
        tracks.push(samples);
    }
    let length = tracks[0].len();
    let mut mixed = Vec::with_capacity(length);
    for index in 0..length {
        let mut sum = 0.0f32;
        for (track, gain) in tracks.iter().zip(gains.iter()) {
            sum += track[index] as f32 * gain;
        }
        mixed.push(sum.clamp(i16::MIN as f32, i16::MAX as f32).round() as i16);
    }
    write_pcm16_stereo(out, &mixed)
}

/// Length in seconds of a PCM WAV file, read from its header only.
///
/// Returns `None` when the file is missing, is not a RIFF/WAVE file, or has
/// no usable `fmt ` and `data` chunks in the first few kilobytes.
pub fn wav_duration_seconds(path: &Path) -> Option<f32> {
    let file = File::open(path).ok()?;
    let mut head = Vec::new();
    file.take(4096).read_to_end(&mut head).ok()?;
    if head.len() < 12 || &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12usize;
    let mut channels = 0u32;
    let mut rate = 0u32;
    let mut bits = 0u32;
    let mut data_size: Option<usize> = None;
    while offset + 8 <= head.len() {
        let id = &head[offset..offset + 4];
        let size = u32::from_le_bytes(head[offset + 4..offset + 8].try_into().ok()?) as usize;
        let body = offset + 8;
        if id == b"fmt " {
            if body + 16 > head.len() {
                return None;
            }
            channels = u16::from_le_bytes(head[body + 2..body + 4].try_into().ok()?) as u32;
            rate = u32::from_le_bytes(head[body + 4..body + 8].try_into().ok()?);
            bits = u16::from_le_bytes(head[body + 14..body + 16].try_into().ok()?) as u32;
        } else if id == b"data" {
            data_size = Some(size);
            break;
        }
        // Chunks are word-aligned. Stop if the next chunk is past the header
        // bytes we read, since `data` normally follows `fmt ` immediately.
        if size > head.len() {
            return None;
        }
        offset = body + size + (size & 1);
    }
    let bytes_per_frame = channels * (bits / 8);
    if bytes_per_frame == 0 || rate == 0 {
        return None;
    }
    let frames = data_size? as u64 / bytes_per_frame as u64;
    Some(frames as f32 / rate as f32)
}

/// Playback length of the stems for a song, taken from `drums.wav`.
pub fn stems_duration(stems_dir: &Path) -> Option<f32> {
    wav_duration_seconds(&stems_dir.join("drums.wav"))
}

/// The gain applied to each stem for a given mute/solo/volume state.
///
/// Solo keeps only that track; a soloed track that is also muted stays
/// silent. Volumes are clamped to 0..1.
pub fn effective_gains(muted: &[bool; 6], solo: Option<usize>, volumes: &[f32; 6]) -> [f32; 6] {
    let mut gains = [0.0f32; 6];
    match solo {
        Some(index) => {
            if index < 6 && !muted[index] {
                gains[index] = volumes[index].clamp(0.0, 1.0);
            }
        }
        None => {
            for index in 0..6 {
                if !muted[index] {
                    gains[index] = volumes[index].clamp(0.0, 1.0);
                }
            }
        }
    }
    gains
}
