//! Deterministic DSP analysis: chroma → chords, key and tempo.

pub mod chords;
pub mod chroma;
pub mod key;
pub mod tempo;
pub mod tuning;

pub use crate::theory::ChordComplexity;

use crate::theory::Analysis;

use crate::audio::{Audio, SILENCE_RMS};
use crate::theory::ChordSegment;

/// Run the full deterministic pipeline with the default (precise) chord detail.
pub fn analyze(audio: &Audio) -> Analysis {
    analyze_with(audio, ChordComplexity::Precise)
}

/// Run the full deterministic pipeline over decoded audio.
pub fn analyze_with(audio: &Audio, complexity: ChordComplexity) -> Analysis {
    let chroma = chroma::compute(audio);
    let bpm = tempo::detect_bpm(audio);
    let onset_phase = bpm.and_then(|value| tempo::detect_beat_phase(audio, value));
    // The onset envelope can lock onto a loud off-beat attack; check the
    // harmonic changes, which sit on the beat, and move the grid if they
    // clearly prefer another phase.
    let beat_phase = match (bpm, onset_phase) {
        (Some(bpm), Some(phase)) => Some(tempo::refine_beat_phase_from_chroma(&chroma, bpm, phase)),
        _ => onset_phase,
    };
    // The metre decides which beat starts the bar and how chord changes are
    // weighted. Without enough music to compare bars the decoder keeps 4/4.
    let meter = match (bpm, beat_phase) {
        (Some(bpm), Some(phase)) => {
            tempo::detect_meter_and_downbeat(audio, &chroma, bpm, phase)
        }
        _ => None,
    };
    let time_signature = meter.map(|(beats, _)| format!("{beats}/4"));
    let (key, grid_phase, mut segments) =
        detect_from_refined(&chroma, bpm, beat_phase, complexity, meter);
    add_no_chord_segments(&mut segments, audio);
    Analysis {
        segments,
        key,
        bpm,
        beat_phase: grid_phase,
        time_signature,
        complexity,
        revision: crate::theory::ANALYSIS_REVISION,
        transpose: 0,
        capo: 0,
        bpm_offset: 0,
        trim_start: 0.0,
        duration: audio.duration,
    }
}

/// Run the key and chord pass on already computed features.
///
/// This is the same pipeline as [`analyze_with`] after chroma and tempo
/// extraction, so the overnight search can score many tunings without decoding
/// the recordings again.
pub fn detect_from_features(
    chroma: &chroma::Chroma,
    bpm: Option<f32>,
    beat_phase: Option<f32>,
    complexity: ChordComplexity,
) -> (Option<String>, Option<f32>, Vec<ChordSegment>) {
    let beat_phase = match (bpm, beat_phase) {
        (Some(bpm), Some(phase)) => Some(tempo::refine_beat_phase_from_chroma(chroma, bpm, phase)),
        _ => beat_phase,
    };
    detect_from_refined(chroma, bpm, beat_phase, complexity, None)
}

/// Key and chord pass with a precomputed metre and refined beat phase.
fn detect_from_refined(
    chroma: &chroma::Chroma,
    bpm: Option<f32>,
    beat_phase: Option<f32>,
    complexity: ChordComplexity,
    meter: Option<(usize, f32)>,
) -> (Option<String>, Option<f32>, Vec<ChordSegment>) {
    let tune = tuning::current();
    // The beat phase locates a beat, not the bar. Chords change on the bar or
    // half-bar, so place the downbeat first and decode against that; without
    // one the plain beat phase still gives a usable grid.
    let (bar_phase, beats_per_bar) = match meter {
        Some((beats, downbeat)) => (Some(downbeat), beats),
        None => {
            let phase = match (bpm, beat_phase) {
                (Some(bpm), Some(phase)) => tempo::detect_downbeat(chroma, bpm, phase),
                _ => None,
            };
            (phase, 4)
        }
    };
    let grid_phase = bar_phase.or(beat_phase);
    // A confident key is offered to the chord decoder as a tie-breaker, so a
    // blurred third cannot turn the tonic major into its parallel minor. A
    // weak key estimate is ignored rather than steering the chords wrong.
    let key = key::detect_with_confidence(chroma)
        .map(|(label, score)| key::refine_key(chroma, complexity, &label, score, bpm, grid_phase));
    let key_hint = key
        .as_ref()
        .filter(|(_, score)| *score >= tune.key_hint_threshold)
        .map(|(key, _)| key.as_str());
    // With a tempo, chords are decoded on the beat grid: real songs change
    // harmony on the bar or half-bar, not on every analysis frame.
    let segments = bpm.map_or_else(
        || chords::detect_with_key(chroma, complexity, key_hint),
        |bpm| {
            chords::detect_with_grid_key_meter(
                chroma,
                complexity,
                bpm,
                grid_phase.unwrap_or(0.0),
                key_hint,
                beats_per_bar,
            )
        },
    );
    (key.map(|(key, _)| key), grid_phase, segments)
}

/// Mark quiet leading and trailing regions as no-chord ("N") segments.
///
/// The app trims leading silence before analysis, so in the app this mainly
/// removes the fade-out or trailing silence from the last chord. Core callers
/// on untrimmed audio get the silent intro as N too, matching the reference
/// app's timeline. The 50 ms RMS window and threshold match the silence
/// detector used to trim leading audio.
fn add_no_chord_segments(segments: &mut Vec<ChordSegment>, audio: &Audio) {
    if segments.is_empty() || audio.samples.is_empty() || audio.sample_rate == 0 {
        return;
    }
    let rate = audio.sample_rate as f32;
    let window = ((rate * 0.05).round() as usize).max(1);
    let frames: Vec<f32> = audio
        .samples
        .chunks(window)
        .map(|chunk| {
            (chunk.iter().map(|sample| sample * sample).sum::<f32>() / chunk.len() as f32).sqrt()
        })
        .collect();
    let Some(first_loud) = frames.iter().position(|rms| *rms >= SILENCE_RMS) else {
        return;
    };
    let last_loud = frames
        .iter()
        .rposition(|rms| *rms >= SILENCE_RMS)
        .unwrap_or(first_loud);
    let frame_seconds = window as f32 / rate;
    let duration = audio.duration;

    let lead_end = (first_loud as f32 * frame_seconds - 0.12).max(0.0);
    if lead_end >= 0.5 && segments.first().is_some_and(|first| first.start < lead_end) {
        segments.retain(|segment| segment.end > lead_end + 0.05);
        if let Some(first) = segments.first_mut() {
            first.start = first.start.max(lead_end);
        }
        if !segments.is_empty() {
            segments.insert(
                0,
                ChordSegment {
                    start: 0.0,
                    end: lead_end,
                    chord: "N".to_string(),
                    confidence: 1.0,
                },
            );
        }
    }

    let trail_start = ((last_loud + 1) as f32 * frame_seconds).min(duration);
    if duration - trail_start >= 0.5 {
        segments.retain(|segment| segment.start < trail_start - 0.02);
        if let Some(last) = segments.last_mut() {
            last.end = last.end.min(trail_start);
        }
        segments.retain(|segment| segment.end > segment.start + 0.01);
        segments.push(ChordSegment {
            start: trail_start,
            end: duration,
            chord: "N".to_string(),
            confidence: 1.0,
        });
    }
}
