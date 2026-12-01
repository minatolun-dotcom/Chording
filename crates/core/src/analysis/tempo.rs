//! Tempo estimation from an onset-strength envelope.

use crate::audio::Audio;

const HOP_SIZE: usize = 512;
const MIN_DURATION_SECONDS: f32 = 2.0;
const MIN_BPM: f32 = 60.0;
const MAX_BPM: f32 = 180.0;

/// Positive energy increases, one spike per note or beat onset, plus the
/// envelope's frame rate.
fn onset_envelope(audio: &Audio) -> Option<(Vec<f32>, f32)> {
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

    let onset: Vec<f32> = energy
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).max(0.0))
        .collect();
    let frame_rate = audio.sample_rate as f32 / HOP_SIZE as f32;
    Some((onset, frame_rate))
}

/// Estimate BPM by autocorrelating a spectral-flux-like onset envelope.
pub fn detect_bpm(audio: &Audio) -> Option<f32> {
    let (onset, frame_rate) = onset_envelope(audio)?;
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

/// Time of the first beat, in seconds, for a known BPM.
///
/// The onset envelope is summed along a pulse train at the detected period;
/// the phase with the strongest onsets is the downbeat. This is approximate —
/// a click track aligns well, while real music with syncopation may be off by
/// one beat — but it gives the timeline a stable grid to snap chords to.
pub fn detect_beat_phase(audio: &Audio, bpm: f32) -> Option<f32> {
    if !bpm.is_finite() || bpm <= 0.0 {
        return None;
    }
    let (onset, frame_rate) = onset_envelope(audio)?;
    let period = (60.0 * frame_rate / bpm).round() as usize;
    if period < 2 || period >= onset.len() {
        return None;
    }

    let mut best_phase = 0usize;
    let mut best_score = 0.0f32;
    for phase in 0..period {
        let score: f32 = (phase..onset.len()).step_by(period).map(|i| onset[i]).sum();
        if score > best_score {
            best_phase = phase;
            best_score = score;
        }
    }
    (best_score > 0.0).then_some(best_phase as f32 / frame_rate)
}
