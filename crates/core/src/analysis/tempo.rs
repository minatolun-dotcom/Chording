//! Tempo estimation from an onset-strength envelope.

use crate::analysis::chroma::Chroma;
use crate::analysis::tuning::{self, Tunables};
use crate::audio::Audio;

const HOP_SIZE: usize = 512;
const MIN_DURATION_SECONDS: f32 = 2.0;
const MIN_BPM: f32 = 60.0;
/// Tempos above this are almost always a subdivision (eighth notes, a busy
/// hi-hat) rather than the beat a player would tap.
const MAX_BPM: f32 = 150.0;
/// Energy frames averaged before the onset difference. A dense mix (cymbals,
/// noise, a pad sustaining under the beat) leaves a floor of small energy
/// changes between real attacks; averaging three frames (~35 ms at 44.1 kHz)
/// keeps the attacks and drops the floor.
const ENERGY_SMOOTHING: usize = 3;
/// Below this tempo the scored winner can be a triplet subdivision: a 63 BPM
/// pulse also repeats every 4/3 of a beat, near 84 BPM, and the prior centred
/// at 100 can lift that reading above the real one.
const SLOW_CHECK_BELOW_BPM: f32 = 100.0;
/// A slow pulse can also lose to a half-note triplet at 3/2 its rate. This is
/// the range where that reading is plausible (a 79 BPM ballad is not a 53 BPM
/// one); the faster candidate must still carry most of the raw periodicity.
const FAST_CHECK_BELOW_BPM: f32 = 90.0;
/// The faster reading only has to be plausible, not already fast: a 59 BPM
/// half-note triplet belongs to an 89 BPM beat, and the old 100 BPM floor
/// excluded exactly that correction (Kill Bill).
const FAST_CANDIDATE_MIN_BPM: f32 = 85.0;
const FAST_CANDIDATE_MAX_BPM: f32 = 140.0;
/// A 6/8 pulse can be read a fourth too fast: the felt beat is three eighths,
/// and a four-against-three cross-rhythm puts its strongest period at 4/3 of
/// that beat (a 78 BPM song reads 104). When the winner sits in this range and
/// a peak at three quarters of its rate still carries most of the periodicity,
/// the slower reading is the beat a listener taps.
const CROSS_RHYTHM_MIN_BPM: f32 = 95.0;
const CROSS_RHYTHM_MAX_BPM: f32 = 125.0;
const CROSS_RHYTHM_RATIO: f32 = 0.75;
/// The peak only has to be near 3/4 of the winner: a live performance drifts,
/// so the true period is found by averaging the lags around it rather than
/// trusting one quantised frame.
const CROSS_RHYTHM_TOLERANCE: f32 = 0.05;

/// Positive energy increases, one spike per note or beat onset, plus the
/// envelope's frame rate.
///
/// `smoothing` is the number of energy frames averaged before the difference.
/// Use `1` for the sharpest attacks and `3` when a noisy mix would otherwise
/// bury the beat in the energy floor.
fn onset_envelope(audio: &Audio, smoothing: usize) -> Option<(Vec<f32>, f32)> {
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

    let smoothing = smoothing.max(1).min(energy.len());
    let smoothed: Vec<f32> = energy
        .windows(smoothing)
        .map(|window| window.iter().sum::<f32>() / smoothing as f32)
        .collect();
    let onset: Vec<f32> = smoothed
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).max(0.0))
        .collect();
    let frame_rate = audio.sample_rate as f32 / HOP_SIZE as f32;
    Some((onset, frame_rate))
}

/// Cached inputs for tempo and beat-phase detection.
#[derive(Clone, Debug)]
pub struct TempoFeatures {
    pub onset_coarse: Vec<f32>,
    pub onset_fine: Vec<f32>,
    pub frame_rate: f32,
}

/// Extract the onset envelopes once, so repeated tuning passes do not scan the
/// audio again.
pub fn features(audio: &Audio) -> Option<TempoFeatures> {
    let (onset_coarse, frame_rate) = onset_envelope(audio, ENERGY_SMOOTHING)?;
    let (onset_fine, _) = onset_envelope(audio, 1)?;
    Some(TempoFeatures {
        onset_coarse,
        onset_fine,
        frame_rate,
    })
}

/// Estimate BPM by autocorrelating a spectral-flux-like onset envelope.
pub fn detect_bpm(audio: &Audio) -> Option<f32> {
    let features = features(audio)?;
    detect_bpm_from_features(&features, &tuning::current())
}

/// Estimate BPM from cached onset features.
pub fn detect_bpm_from_features(features: &TempoFeatures, tune: &Tunables) -> Option<f32> {
    let onset = &features.onset_coarse;
    let frame_rate = features.frame_rate;
    let min_lag = (60.0 * frame_rate / MAX_BPM).floor().max(1.0) as usize;
    let max_lag = ((60.0 * frame_rate / MIN_BPM).ceil() as usize).min(onset.len() - 1);
    if min_lag >= max_lag {
        return None;
    }

    // Correlation is taken with the mean removed and the variance divided out.
    // The raw dot product is dominated by the envelope's noise floor: on a
    // sustained pad with an eighth-note arpeggio every lag scored within a few
    // percent of every other, leaving the tempo prior to pick a fast wrong
    // peak (a 70 BPM worship loop came back as 110). Centring keeps the
    // periodic attacks and discards the floor.
    let mean = onset.iter().sum::<f32>() / onset.len() as f32;
    let variance = onset
        .iter()
        .map(|value| (value - mean) * (value - mean))
        .sum::<f32>()
        / onset.len() as f32;
    let correlation = |lag: usize| -> f32 {
        if lag == 0 || lag >= onset.len() || variance <= 0.0 {
            return 0.0;
        }
        (lag..onset.len())
            .map(|i| (onset[i] - mean) * (onset[i - lag] - mean))
            .sum::<f32>()
            / ((onset.len() - lag) as f32 * variance)
    };

    let mut strengths = vec![0.0f32; max_lag + 1];
    let mut best: Option<(usize, f32, f32)> = None;
    for (lag, slot) in strengths
        .iter_mut()
        .enumerate()
        .take(max_lag + 1)
        .skip(min_lag)
    {
        let strength = correlation(lag);
        *slot = strength;
        if strength <= 0.0 {
            continue;
        }
        let bpm = 60.0 * frame_rate / lag as f32;
        let prior = (-0.5 * ((bpm / tune.preferred_bpm).log2() / tune.prior_sigma).powi(2)).exp();
        let score = strength * prior;
        if best.is_none_or(|(_, _, best_score)| score > best_score) {
            best = Some((lag, strength, score));
        }
    }

    let (mut lag, mut strength, _) = best?;
    let mut bpm = 60.0 * frame_rate / lag as f32;
    // A slow pulse can lose to its own triplet subdivision on the prior alone.
    // When raw periodicity says a clearly slower peak is stronger, trust it.
    if bpm < SLOW_CHECK_BELOW_BPM {
        let ceiling = bpm * tune.slower_peak_ratio;
        let mut slower: Option<(usize, f32)> = None;
        for candidate in min_lag..=max_lag {
            let candidate_bpm = 60.0 * frame_rate / candidate as f32;
            if candidate_bpm > ceiling {
                continue;
            }
            let value = strengths[candidate];
            if value <= 0.0 {
                continue;
            }
            let before = if candidate > min_lag {
                strengths[candidate - 1]
            } else {
                0.0
            };
            let after = strengths.get(candidate + 1).copied().unwrap_or(0.0);
            if value < before || value < after {
                continue;
            }
            if slower.is_none_or(|(_, best_value)| value > best_value) {
                slower = Some((candidate, value));
            }
        }
        if let Some((candidate, value)) = slower
            && value >= strength * tune.slower_peak_strength
        {
            lag = candidate;
            strength = value;
            bpm = 60.0 * frame_rate / lag as f32;
        }
    }
    // A slow reading can also be the half-note triplet of a faster beat: an
    // 80 BPM shuffle is often really 120. Only take the 3:2 reading when the
    // faster pulse is clearly present, so a genuine 76 BPM song stays put.
    if bpm < FAST_CHECK_BELOW_BPM {
        let candidate_bpm = bpm * 1.5;
        if (FAST_CANDIDATE_MIN_BPM..=FAST_CANDIDATE_MAX_BPM).contains(&candidate_bpm) {
            let candidate = (60.0 * frame_rate / candidate_bpm).round() as usize;
            let value = strengths.get(candidate).copied().unwrap_or(0.0);
            if value >= strength * tune.fast_peak_strength {
                lag = candidate;
                strength = value;
                bpm = candidate_bpm;
            }
        }
    }
    // A 6/8 pulse read a fourth too fast: four cross-rhythm attacks per three
    // beats can outscore the beat they subdivide. Average the lags around the
    // 4:3 point so a drifting live performance lands on the beat rather than
    // one quantised frame either side of it.
    if (CROSS_RHYTHM_MIN_BPM..=CROSS_RHYTHM_MAX_BPM).contains(&bpm) {
        let expected_lag = lag as f32 / CROSS_RHYTHM_RATIO;
        let low = expected_lag * (1.0 - CROSS_RHYTHM_TOLERANCE);
        let high = expected_lag * (1.0 + CROSS_RHYTHM_TOLERANCE);
        let mut peak = 0.0f32;
        let mut weighted_lag = 0.0f32;
        let mut total = 0.0f32;
        for candidate in min_lag..=max_lag {
            let distance = candidate as f32;
            if distance < low || distance > high {
                continue;
            }
            let value = strengths[candidate];
            if value <= 0.0 {
                continue;
            }
            peak = peak.max(value);
            weighted_lag += distance * value;
            total += value;
        }
        if total > 0.0 && peak >= strength * tune.cross_rhythm_peak_strength {
            let refined = weighted_lag / total;
            lag = refined.round() as usize;
            strength = strengths[lag];
            bpm = 60.0 * frame_rate / refined;
        }
    }

    let folded = if bpm <= tune.half_time_above_bpm {
        bpm
    } else {
        // The song is probably counted at half this speed. Only fold when the
        // slower pulse is genuinely there, not just an artifact of the window.
        let half_bpm = bpm / 2.0;
        if half_bpm < MIN_BPM {
            bpm
        } else {
            let half_lag = lag * 2;
            let half_strength = correlation(half_lag);
            let ratio = if strength > 0.0 {
                half_strength / strength
            } else {
                0.0
            };
            if ratio >= tune.half_time_ratio && half_bpm >= 65.0 {
                half_bpm
            } else {
                bpm
            }
        }
    };
    // Autocorrelation can only pick an integer lag, which steps the tempo by
    // about a BPM or more. Fit the onset peaks across the whole song to get a
    // continuous tempo and phase, so the beat grid stays on the beat from the
    // first bar to the last instead of drifting away.
    let refined = refine_tempo_and_phase(&features.onset_fine, frame_rate, folded)
        .map(|(refined_bpm, _)| refined_bpm)
        .filter(|refined_bpm| (refined_bpm / folded - 1.0).abs() < 0.03)
        .unwrap_or(folded);
    Some(refined)
}

/// A local peak in the onset envelope, with its weight and time in frames.
struct OnsetPeak {
    time: f32,
    weight: f32,
}

/// Find the attacks in an onset envelope, with sub-frame peak times.
///
/// `onset[i]` is the rise between chunks `i` and `i + 1`, so an attack sits
/// at the boundary `i + 1` rather than at chunk `i`.
fn onset_peaks(onset: &[f32]) -> Vec<OnsetPeak> {
    let loudest = onset.iter().copied().fold(0.0f32, f32::max);
    if loudest <= 0.0 {
        return Vec::new();
    }
    let floor = loudest * 0.05;
    let mut peaks = Vec::new();
    for i in 0..onset.len() {
        let value = onset[i];
        if value <= floor {
            continue;
        }
        let before = if i > 0 { onset[i - 1] } else { 0.0 };
        let after = onset.get(i + 1).copied().unwrap_or(0.0);
        if value < before || value < after || (value == before && value == after) {
            continue;
        }
        let denom = before - 2.0 * value + after;
        let delta = if denom.abs() > 1e-9 {
            (0.5 * (before - after) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        peaks.push(OnsetPeak {
            time: i as f32 + 1.0 + delta,
            weight: value,
        });
    }
    peaks
}

/// Fold the attacks onto one period and return the best cluster mass and its
/// phase, in onset frames. A tolerance of one frame is about 12 ms, which is
/// wide enough for a live attack and narrow enough to keep eighths apart.
fn grid_phase(peaks: &[OnsetPeak], period: f32) -> Option<(f32, f32)> {
    if peaks.is_empty() || !period.is_finite() || period <= 1.0 {
        return None;
    }
    let bins = ((period * 4.0).round() as usize).clamp(16, 512);
    let bin_width = period / bins as f32;
    let mut hist = vec![0.0f32; bins];
    for peak in peaks {
        let residue = peak.time.rem_euclid(period);
        let bin = ((residue / period) * bins as f32).floor() as usize % bins;
        hist[bin] += peak.weight;
    }
    let radius = (1.0 / bin_width).ceil().max(1.0) as isize;
    let mut best_mass = 0.0f32;
    let mut best_bin = 0usize;
    for center in 0..bins {
        let mut mass = 0.0f32;
        for offset in -radius..=radius {
            let index = (center as isize + offset).rem_euclid(bins as isize) as usize;
            mass += hist[index];
        }
        if mass > best_mass {
            best_mass = mass;
            best_bin = center;
        }
    }
    if best_mass <= 0.0 {
        return None;
    }
    let phase0 = (best_bin as f32 + 0.5) * bin_width;
    let mut weight_sum = 0.0f32;
    let mut delta_sum = 0.0f32;
    for peak in peaks {
        let mut delta = peak.time.rem_euclid(period) - phase0;
        if delta > period * 0.5 {
            delta -= period;
        }
        if delta < -period * 0.5 {
            delta += period;
        }
        if delta.abs() <= 1.0 {
            weight_sum += peak.weight;
            delta_sum += peak.weight * delta;
        }
    }
    let phase = if weight_sum > 0.0 {
        phase0 + delta_sum / weight_sum
    } else {
        phase0
    };
    Some((best_mass, phase.rem_euclid(period)))
}

/// Refine a coarse tempo and find the beat phase from the fine onset peaks.
///
/// Stage one searches around the integer-lag tempo, stage two narrows the
/// result, and a weighted line fit through the attacks near the grid gives a
/// continuous tempo and phase over the whole song.
fn refine_tempo_and_phase(
    onset: &[f32],
    frame_rate: f32,
    bpm: f32,
) -> Option<(f32, f32)> {
    if !bpm.is_finite() || bpm <= 0.0 || frame_rate <= 0.0 {
        return None;
    }
    let peaks = onset_peaks(onset);
    if peaks.len() < 2 {
        return None;
    }
    let period_for = |candidate: f32| 60.0 * frame_rate / candidate;

    let mut coarse_bpm = bpm;
    let mut coarse_score = -1.0f32;
    for step in 0..=200 {
        let candidate = bpm * (0.98 + 0.04 * step as f32 / 200.0);
        let Some((score, _)) = grid_phase(&peaks, period_for(candidate)) else {
            continue;
        };
        if score > coarse_score {
            coarse_score = score;
            coarse_bpm = candidate;
        }
    }

    let mut fine_bpm = coarse_bpm;
    let mut fine_score = -1.0f32;
    for step in -60..=60 {
        let candidate = coarse_bpm + step as f32 * 0.001;
        let Some((score, _)) = grid_phase(&peaks, period_for(candidate)) else {
            continue;
        };
        if score > fine_score {
            fine_score = score;
            fine_bpm = candidate;
        }
    }

    let period_guess = period_for(fine_bpm).clamp(2.0, onset.len() as f32);
    let (_, phase_guess) = grid_phase(&peaks, period_guess)?;

    // Weighted least squares for t = intercept + period * k over attacks that
    // sit on the grid. This uses the full song length, so the tempo error is
    // far smaller than a single analysis frame can resolve.
    let (mut sw, mut sk, mut st, mut skk, mut skt) =
        (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for peak in &peaks {
        let residue = (peak.time - phase_guess).rem_euclid(period_guess);
        let delta = if residue > period_guess * 0.5 {
            residue - period_guess
        } else {
            residue
        };
        if delta.abs() > 1.25 {
            continue;
        }
        let k = ((peak.time - phase_guess) / period_guess).round();
        let weight = peak.weight;
        sw += weight;
        sk += weight * k;
        st += weight * peak.time;
        skk += weight * k * k;
        skt += weight * k * peak.time;
    }
    let mut period = period_guess;
    let mut phase = phase_guess;
    let denom = sw * skk - sk * sk;
    if sw > 0.0 && denom > 1e-6 {
        let slope = (sw * skt - sk * st) / denom;
        if slope > period_guess * 0.95 && slope < period_guess * 1.05 {
            let intercept = (st - slope * sk) / sw;
            period = slope;
            phase = intercept.rem_euclid(period);
        }
    }
    Some((60.0 * frame_rate / period, phase / frame_rate))
}

/// How sharply the harmony changes around each frame, on a 0–1 scale.
///
/// The two sides of a frame are average chroma profiles over about 90 ms each.
/// A long window keeps a short percussive click from looking like a chord
/// change, while a real chord change fills the whole side.
pub(crate) fn harmonic_novelty(chroma: &Chroma) -> Vec<f32> {
    let hop = chroma.hop_seconds;
    let frames = chroma.frames.len();
    if hop <= 0.0 || frames == 0 {
        return Vec::new();
    }
    let radius = ((0.09 / hop).round() as usize).clamp(3, 16);
    let mut novelty = vec![0.0f32; frames];
    if frames <= radius * 2 {
        return novelty;
    }
    for index in radius..frames - radius {
        let mut before = [0.0f32; 12];
        let mut after = [0.0f32; 12];
        for step in 0..radius {
            for class in 0..12 {
                before[class] += chroma.frames[index - radius + step][class];
                after[class] += chroma.frames[index + step][class];
            }
        }
        let mut dot = 0.0f32;
        let mut norm_before = 0.0f32;
        let mut norm_after = 0.0f32;
        for class in 0..12 {
            dot += before[class] * after[class];
            norm_before += before[class] * before[class];
            norm_after += after[class] * after[class];
        }
        if norm_before > 0.0 && norm_after > 0.0 {
            novelty[index] = (1.0 - dot / (norm_before.sqrt() * norm_after.sqrt())).max(0.0);
        }
    }
    novelty
}

/// Refine the beat phase with the harmony's own changes.
///
/// The onset envelope says where attacks are, but a loud off-beat hi-hat or
/// arpeggio can make the off-beat the strongest attack and pull the whole
/// chord grid half a beat away from the bar line. Chords change on beats, not
/// between them, so the phase that collects the harmonic changes is the beat
/// phase. If that phase clearly disagrees with the onset phase, use it.
///
/// Returns the refined phase, kept on the same beat lattice as
/// `onset_phase` (an integer number of beats away).
pub fn refine_beat_phase_from_chroma(chroma: &Chroma, bpm: f32, onset_phase: f32) -> f32 {
    if !bpm.is_finite()
        || bpm <= 0.0
        || chroma.frames.len() < 8
        || chroma.hop_seconds <= 0.0
    {
        return onset_phase;
    }
    let period = 60.0 / bpm;
    if !period.is_finite() || period <= 0.0 {
        return onset_phase;
    }
    let hop = chroma.hop_seconds;
    let novelty = harmonic_novelty(chroma);
    if novelty.is_empty() {
        return onset_phase;
    }

    // Sum the novelty along a beat grid at each candidate phase. A chord
    // change makes a peak in the novelty; the real beat phase collects a peak
    // on every change while the half-beat phase sits in the quiet gaps.
    let score_at = |phase: f32| -> f32 {
        let start = ((chroma.center_offset - phase) / hop).ceil() as i64;
        let end = ((chroma.duration() - phase) / hop).floor() as i64;
        let mut sum = 0.0f32;
        let mut beat = start;
        while beat <= end {
            let time = phase + beat as f32 * period;
            let frame = (time - chroma.center_offset) / hop;
            let low = frame.floor().max(0.0) as usize;
            let high = (frame.ceil().max(0.0) as usize).min(novelty.len().saturating_sub(1));
            if low < novelty.len() {
                let weight = (frame - frame.floor()).clamp(0.0, 1.0);
                sum += novelty[low] * (1.0 - weight) + novelty[high] * weight;
            }
            beat += 1;
        }
        sum
    };

    let bins = 96usize;
    let mut best_phase = onset_phase.rem_euclid(period);
    let mut best_score = -1.0f32;
    for bin in 0..bins {
        let phase = bin as f32 * period / bins as f32;
        let score = score_at(phase);
        if score > best_score {
            best_score = score;
            best_phase = phase;
        }
    }
    let onset = onset_phase.rem_euclid(period);
    let onset_score = score_at(onset);
    // Only override the onset phase when the harmony clearly prefers another
    // position; a song whose chords change mid-beat or smear over a bar keeps
    // the attack-based beat.
    if best_score > onset_score * 1.3 && best_score > 0.0 {
        let nearest_beat = ((onset_phase - best_phase) / period).round();
        best_phase + nearest_beat * period
    } else {
        onset_phase
    }
}

/// Time of the first beat, in seconds, for a known BPM.
///
/// The onset envelope is summed along a pulse train at the detected period;
/// the phase with the strongest onsets is the downbeat. This is approximate —
/// a click track aligns well, while real music with syncopation may be off by
/// one beat — but it gives the timeline a stable grid to snap chords to.
pub fn detect_beat_phase(audio: &Audio, bpm: f32) -> Option<f32> {
    let (onset, frame_rate) = onset_envelope(audio, 1)?;
    beat_phase_from_onset(&onset, frame_rate, bpm)
}

/// Time of the first beat from cached onset features.
pub fn detect_beat_phase_from_features(features: &TempoFeatures, bpm: f32) -> Option<f32> {
    beat_phase_from_onset(&features.onset_fine, features.frame_rate, bpm)
}

fn beat_phase_from_onset(onset: &[f32], frame_rate: f32, bpm: f32) -> Option<f32> {
    if !bpm.is_finite() || bpm <= 0.0 || frame_rate <= 0.0 {
        return None;
    }
    let period = 60.0 * frame_rate / bpm;
    if !period.is_finite() || period <= 1.0 || period >= onset.len() as f32 {
        return None;
    }
    let peaks = onset_peaks(onset);
    if peaks.len() < 2 {
        return None;
    }
    let (score, phase) = grid_phase(&peaks, period)?;
    (score > 0.0).then_some(phase / frame_rate)
}

/// Beats per bar assumed when placing the downbeat.
const BEATS_PER_BAR: usize = 4;

/// Estimate the downbeat from harmonic self-similarity.
///
/// [`detect_beat_phase`] only says where *a* beat is: which one starts the bar
/// is a different question, and guessing wrong puts every chord change a beat
/// or two off the barline. For each of the four possible bar offsets this
/// compares the chroma averaged over a bar with the bar four beats later. A
/// song loops on the bar, so the offset whose bars agree best is the downbeat.
///
/// Returns the first downbeat at or after the start of the audio, in seconds,
/// or `None` when there is not enough music to compare two bars (the caller
/// should then keep the plain beat phase).
///
/// This is a harmonic cue, not a drum cue: a track whose chords repeat every
/// bar is placed reliably, while a through-composed piece may not agree at any
/// offset and simply keeps the first candidate.
pub fn detect_downbeat(chroma: &Chroma, bpm: f32, beat_phase: f32) -> Option<f32> {
    if !bpm.is_finite() || bpm <= 0.0 || chroma.frames.is_empty() || chroma.hop_seconds <= 0.0 {
        return None;
    }
    let period = 60.0 / bpm;
    if !period.is_finite() || period <= 0.0 {
        return None;
    }

    let duration = chroma.duration();
    // The grid is a lattice, so the first beat may sit before zero.
    let first_beat = ((0.0 - beat_phase) / period).floor() as i64;
    let last_beat = ((duration - beat_phase) / period).floor() as i64;
    if last_beat - first_beat + 1 < (BEATS_PER_BAR * 2) as i64 {
        return None;
    }

    let count = (last_beat - first_beat + 1) as usize;
    let mut sums = vec![[0.0f32; 12]; count];
    let mut seen = vec![0usize; count];
    for (index, frame) in chroma.frames.iter().enumerate() {
        let time = chroma.frame_time(index);
        let beat = ((time - beat_phase) / period).floor() as i64 - first_beat;
        let slot = beat.clamp(0, count as i64 - 1) as usize;
        for (class, value) in frame.iter().enumerate() {
            sums[slot][class] += value;
        }
        seen[slot] += 1;
    }

    // One normalised chroma vector per beat; silence stays a zero vector.
    let beats: Vec<[f32; 12]> = sums
        .into_iter()
        .zip(seen)
        .map(|(sum, frames)| {
            if frames == 0 {
                return [0.0; 12];
            }
            let mut mean = sum.map(|value| value / frames as f32);
            let norm = mean.iter().map(|value| value * value).sum::<f32>().sqrt();
            if norm > 0.0 {
                for value in &mut mean {
                    *value /= norm;
                }
            }
            mean
        })
        .collect();

    // How much the harmony moves between one beat and the next. A real song
    // changes chord on the bar line far more often than on beat 2 or 4, so the
    // offset that collects the strongest changes is the downbeat. This matters
    // when a track has only two bars to compare: self-similarity alone can
    // pick beat 2, which shifts every chord boundary by a beat and hides the
    // half-bar changes the grid exists to catch.
    let novelty: Vec<f32> = beats
        .windows(2)
        .map(|pair| 1.0 - pair[0].iter().zip(pair[1]).map(|(a, b)| a * b).sum::<f32>())
        .collect();

    let mut best: Option<(usize, f32)> = None;
    for offset in 0..BEATS_PER_BAR {
        let mut score = 0.0;
        let mut pairs = 0usize;
        for beat in (offset..beats.len()).step_by(BEATS_PER_BAR) {
            let Some(ahead) = beats.get(beat + BEATS_PER_BAR) else {
                break;
            };
            let similarity: f32 = beats[beat].iter().zip(ahead).map(|(a, b)| a * b).sum();
            if similarity <= 0.0 {
                continue;
            }
            score += similarity;
            pairs += 1;
        }
        let mut changes = 0.0;
        let mut boundaries = 0usize;
        for beat in (offset..beats.len()).step_by(BEATS_PER_BAR) {
            if beat == 0 {
                continue;
            }
            if let Some(value) = novelty.get(beat - 1) {
                changes += value;
                boundaries += 1;
            }
        }
        if pairs == 0 && boundaries == 0 {
            continue;
        }
        let similarity = if pairs == 0 {
            0.0
        } else {
            score / pairs as f32
        };
        let novelty = if boundaries == 0 {
            0.0
        } else {
            changes / boundaries as f32
        };
        // Both cues are on a 0–1 scale. Similarity says the bar repeats;
        // novelty says the harmony restarts here.
        let score = 0.5 * similarity + 0.5 * novelty;
        // Strict comparison keeps the lowest offset when bars repeat evenly.
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((offset, score));
        }
    }

    let (offset, _) = best?;
    let bar = period * BEATS_PER_BAR as f32;
    // The slot index counts from the first grid beat at or before zero, so
    // add that origin before converting back to a time. Returning the raw
    // beat phase here would leave the decoder placing bar one at an arbitrary
    // index, so changes that really land on the bar line were charged the
    // weak-beat penalty — and dropped.
    let downbeat = beat_phase + (first_beat + offset as i64) as f32 * period;
    Some(downbeat.rem_euclid(bar))
}
