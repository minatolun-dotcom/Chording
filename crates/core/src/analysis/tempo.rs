//! Tempo estimation from an onset-strength envelope.

use crate::audio::Audio;

const HOP_SIZE: usize = 512;
const MIN_DURATION_SECONDS: f32 = 2.0;
const MIN_BPM: f32 = 60.0;
const MAX_BPM: f32 = 180.0;

/// Estimate BPM by autocorrelating a spectral-flux-like onset envelope.
pub fn detect_bpm(audio: &Audio) -> Option<f32> {
    if audio.duration < MIN_DURATION_SECONDS || audio.sample_rate == 0 {
        return None;
    }

    let energy: Vec<f32> = audio
        .samples
        .chunks(HOP_SIZE)
        .map(|chunk| {
            (chunk.iter().map(|sample| sample * sample).sum::<f32>() / chunk.len() as f32).sqrt()
        })
        .collect();
    let loudest = energy.iter().copied().fold(0.0f32, f32::max);
    if loudest < 1e-5 || energy.len() < 3 {
        return None;
    }

    // Positive energy increases: one spike per note or beat onset.
    let onset: Vec<f32> = energy
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).max(0.0))
        .collect();

    let frame_rate = audio.sample_rate as f32 / HOP_SIZE as f32;
    let min_lag = (60.0 * frame_rate / MAX_BPM).floor().max(1.0) as usize;
    let max_lag = ((60.0 * frame_rate / MIN_BPM).ceil() as usize).min(onset.len() - 1);
    if min_lag >= max_lag {
        return None;
    }

    let mut best: Option<(usize, f32)> = None;
    for lag in min_lag..=max_lag {
        let mut correlation = 0.0;
        for i in lag..onset.len() {
            correlation += onset[i] * onset[i - lag];
        }
        if correlation <= 0.0 {
            continue;
        }
        let overlap = (onset.len() - lag) as f32;
        let bpm = 60.0 * frame_rate / lag as f32;
        // Mild preference for tempos around 120 BPM avoids octave errors.
        let prior = (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp();
        let score = correlation / overlap * prior;
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((lag, score));
        }
    }

    best.map(|(lag, _)| 60.0 * frame_rate / lag as f32)
}
