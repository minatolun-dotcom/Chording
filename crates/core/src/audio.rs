use std::fmt;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use symphonia::core::audio::Signal;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const TARGET_SAMPLE_RATE: u32 = 44_100;

/// Mono PCM audio at a fixed sample rate.
#[derive(Debug, Clone)]
pub struct Audio {
    pub samples: Vec<f32>,
    /// The stereo side channel `(L - R) / 2` when the source has one. Centre
    /// panned content cancels here, which isolates a lead vocal for discounting
    /// without a separation model. Empty for mono and synthetic test audio.
    pub side: Vec<f32>,
    pub sample_rate: u32,
    pub duration: f32,
}

#[derive(Debug)]
pub struct AudioError(String);

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AudioError {}

impl From<SymphoniaError> for AudioError {
    fn from(err: SymphoniaError) -> Self {
        Self(err.to_string())
    }
}

impl From<std::io::Error> for AudioError {
    fn from(err: std::io::Error) -> Self {
        Self(err.to_string())
    }
}

pub fn from_pcm(samples: Vec<f32>, sample_rate: u32) -> Audio {
    let duration = if sample_rate == 0 {
        0.0
    } else {
        samples.len() as f32 / sample_rate as f32
    };
    Audio {
        samples,
        side: Vec::new(),
        sample_rate,
        duration,
    }
}

/// Decode any format symphonia supports into mono 44.1 kHz f32 PCM.
pub fn decode(path: &Path) -> Result<Audio, AudioError> {
    let file = File::open(path)?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut probed = symphonia::default::get_probe().format(
        &Hint::new(),
        source,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;
    let track = probed
        .format
        .default_track()
        .ok_or_else(|| AudioError("no audio track found".into()))?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| AudioError("sample rate unknown".into()))?;
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;

    let mut mono = Vec::<f32>::new();
    let mut side = Vec::<f32>::new();
    let mut has_side = true;
    loop {
        let packet = match probed.format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(err) => return Err(err.into()),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet)?;
        let mut buffer = decoded.make_equivalent::<f32>();
        decoded.convert(&mut buffer);
        let plane_ref = buffer.planes();
        let planes = plane_ref.planes();
        if planes.is_empty() {
            continue;
        }
        let frames = buffer.frames();
        for frame in 0..frames {
            let mut sum = 0.0;
            for plane in planes.iter() {
                sum += plane[frame];
            }
            mono.push(sum / planes.len() as f32);
            if planes.len() >= 2 {
                side.push((planes[0][frame] - planes[1][frame]) * 0.5);
            }
        }
        if planes.len() < 2 {
            has_side = false;
        }
    }

    let samples = resample(&mono, sample_rate, TARGET_SAMPLE_RATE);
    let mut audio = from_pcm(samples, TARGET_SAMPLE_RATE);
    if has_side {
        audio.side = resample(&side, sample_rate, TARGET_SAMPLE_RATE);
    }
    Ok(audio)
}

/// RMS amplitude below which a 50 ms slice counts as blank (about -38 dBFS).
pub(crate) const SILENCE_RMS: f32 = 0.012;
const SILENCE_WINDOW: f32 = 0.05;
/// Audio kept before the first loud slice so a soft attack is not clipped.
const SILENCE_LEAD_IN: f32 = 0.12;
/// Shorter skips are not worth shifting the timeline for.
const MIN_TRIM: f32 = 0.5;

/// Seconds of leading near-silence in a decoded track, or 0 when the music
/// starts right away or the track never gets loud enough.
pub fn leading_silence(samples: &[f32], sample_rate: u32) -> f32 {
    if samples.is_empty() || sample_rate == 0 {
        return 0.0;
    }
    let window = ((sample_rate as f32 * SILENCE_WINDOW).round() as usize).max(1);
    let first_loud = samples.chunks(window).position(|chunk| {
        let sum: f32 = chunk.iter().map(|sample| sample * sample).sum();
        (sum / chunk.len() as f32).sqrt() >= SILENCE_RMS
    });
    let Some(index) = first_loud else {
        return 0.0;
    };
    let start = index as f32 * window as f32 / sample_rate as f32;
    let trim = (start - SILENCE_LEAD_IN).max(0.0);
    if trim >= MIN_TRIM { trim } else { 0.0 }
}

/// Decode a file and remove its leading near-silence. Returns the trimmed
/// audio and the seconds skipped, so playback can start at the same point in
/// the original file.
pub fn decode_trimmed(path: &Path) -> Result<(Audio, f32), AudioError> {
    let mut audio = decode(path)?;
    let trim = leading_silence(&audio.samples, audio.sample_rate);
    if trim > 0.0 {
        let skip = ((trim * audio.sample_rate as f32).round() as usize).min(audio.samples.len());
        audio.samples.drain(..skip);
        if audio.side.len() > skip {
            audio.side.drain(..skip);
        } else {
            audio.side.clear();
        }
        audio.duration = audio.samples.len() as f32 / audio.sample_rate as f32;
    }
    Ok((audio, trim))
}

/// Decode any format symphonia supports into raw stereo f32 PCM at its native
/// sample rate, trimmed of leading near-silence the same way
/// [`decode_trimmed`] trims it. Samples are interleaved `[left, right, ...]`
/// little-endian. Mono sources are duplicated to both sides. Returns the
/// source sample rate.
pub fn decode_stereo_raw(path: &Path, out: &Path) -> Result<u32, AudioError> {
    let file = File::open(path)?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut probed = symphonia::default::get_probe().format(
        &Hint::new(),
        source,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;
    let track = probed
        .format
        .default_track()
        .ok_or_else(|| AudioError("no audio track found".into()))?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| AudioError("sample rate unknown".into()))?;
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;

    let mut left = Vec::<f32>::new();
    let mut right = Vec::<f32>::new();
    loop {
        let packet = match probed.format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(err) => return Err(err.into()),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet)?;
        let mut buffer = decoded.make_equivalent::<f32>();
        decoded.convert(&mut buffer);
        let plane_ref = buffer.planes();
        let planes = plane_ref.planes();
        if planes.is_empty() {
            continue;
        }
        let frames = buffer.frames();
        for frame in 0..frames {
            if planes.len() == 1 {
                let sample = planes[0][frame];
                left.push(sample);
                right.push(sample);
            } else {
                left.push(planes[0][frame]);
                right.push(planes[1][frame]);
            }
        }
    }

    let trim = leading_silence_stereo(&left, &right, sample_rate);
    let skip = if trim > 0.0 {
        ((trim * sample_rate as f32).round() as usize).min(left.len())
    } else {
        0
    };
    let mut writer = BufWriter::new(File::create(out)?);
    let mut pair = [0u8; 8];
    for index in skip..left.len() {
        pair[..4].copy_from_slice(&left[index].to_le_bytes());
        pair[4..].copy_from_slice(&right[index].to_le_bytes());
        writer.write_all(&pair)?;
    }
    writer.flush()?;
    Ok(sample_rate)
}

/// [`leading_silence`] over stereo channels without building a mono copy.
fn leading_silence_stereo(left: &[f32], right: &[f32], sample_rate: u32) -> f32 {
    if left.is_empty() || sample_rate == 0 {
        return 0.0;
    }
    let window = ((sample_rate as f32 * SILENCE_WINDOW).round() as usize).max(1);
    let mut first_loud = None;
    for (index, (left_chunk, right_chunk)) in
        left.chunks(window).zip(right.chunks(window)).enumerate()
    {
        let count = left_chunk.len().min(right_chunk.len());
        if count == 0 {
            break;
        }
        let sum: f32 = left_chunk
            .iter()
            .zip(right_chunk)
            .map(|(l, r)| {
                let mid = (l + r) * 0.5;
                mid * mid
            })
            .sum();
        if (sum / count as f32).sqrt() >= SILENCE_RMS {
            first_loud = Some(index);
            break;
        }
    }
    let Some(index) = first_loud else {
        return 0.0;
    };
    let start = index as f32 * window as f32 / sample_rate as f32;
    let trim = (start - SILENCE_LEAD_IN).max(0.0);
    if trim >= MIN_TRIM { trim } else { 0.0 }
}

fn resample(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if input.is_empty() || from_rate == to_rate {
        return input.to_vec();
    }
    let ratio = f64::from(from_rate) / f64::from(to_rate);
    let out_len = ((input.len() as f64) / ratio) as usize;
    (0..out_len)
        .map(|i| {
            let pos = (i as f64) * ratio;
            let left = pos.floor() as usize;
            let right = (left + 1).min(input.len() - 1);
            let fraction = pos - pos.floor();
            input[left] * (1.0 - fraction) as f32 + input[right] * fraction as f32
        })
        .collect()
}
