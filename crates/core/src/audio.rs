use std::fmt;
use std::fs::File;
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
