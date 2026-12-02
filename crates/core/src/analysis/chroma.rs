use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

use crate::audio::Audio;

const FFT_SIZE: usize = 4096;
const HOP_SIZE: usize = 1024;
/// Peak picking ignores bins below this fraction of the frame's strongest bin.
/// Bins this quiet are noise or reverb tails, not played notes.
const PEAK_FLOOR: f32 = 0.01;
/// A bin is a peak when it is the largest within this many bins either side.
/// The window is wide enough to skip the ripple inside one low note's lobe.
const PEAK_REACH: usize = 2;
/// Below this the piano's lowest notes live, but the FFT can no longer resolve
/// semitones here (at 44.1 kHz a 4096-point FFT has 10.8 Hz bins, while D2 and
/// D#2 are only 4.4 Hz apart). Folding those bins into pitch classes is how
/// bass notes used to leak into unrelated chords.
const MIN_FREQUENCY: f32 = 70.0;
/// Above this, cymbals and breath dominate and add nothing to harmony.
const MAX_FREQUENCY: f32 = 3000.0;

/// L2-normalised semitone energies, one frame per hop.
#[derive(Debug, Clone)]
pub struct Chroma {
    pub frames: Vec<[f32; 12]>,
    pub hop_seconds: f32,
}

/// Compute a harmonic pitch class profile by picking spectral peaks.
///
/// Summing every FFT bin into its nearest semitone (the previous approach)
/// lets unresolved bass bins and strong upper harmonics paint the whole
/// chromatic scale: a D major song could come back with Dm, G# and Cm7b5.
/// Peaks are sparse and land on the played partials, so the profile follows
/// the notes that are actually sounding.
pub fn compute(audio: &Audio) -> Chroma {
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let window: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos())
        .collect();

    let mut frames = Vec::new();
    let mut start = 0;
    while start + FFT_SIZE <= audio.samples.len() {
        let mut buffer: Vec<Complex<f32>> = (0..FFT_SIZE)
            .map(|i| Complex::new(audio.samples[start + i] * window[i], 0.0))
            .collect();
        fft.process(&mut buffer);

        // Compress before comparing peaks: a loud fundamental would otherwise
        // hide every quieter note in the chord.
        let magnitudes: Vec<f32> = buffer[..FFT_SIZE / 2]
            .iter()
            .map(|value| (1.0 + value.norm()).ln())
            .collect();
        let loudest = magnitudes.iter().copied().fold(0.0f32, f32::max);
        let floor = (1.0 + loudest.exp_m1() * PEAK_FLOOR).ln();

        let mut bins = [0.0f32; 12];
        for k in 1..magnitudes.len().saturating_sub(1) {
            let frequency = k as f32 * audio.sample_rate as f32 / FFT_SIZE as f32;
            if !(MIN_FREQUENCY..=MAX_FREQUENCY).contains(&frequency) {
                continue;
            }
            let value = magnitudes[k];
            if value <= floor {
                continue;
            }
            let from = k.saturating_sub(PEAK_REACH);
            let to = (k + PEAK_REACH + 1).min(magnitudes.len());
            if magnitudes[from..to].iter().any(|other| *other > value) {
                continue;
            }
            let midi = 69.0 + 12.0 * (frequency / 440.0).log2();
            let class = (midi.round() as i32).rem_euclid(12) as usize;
            // Keep only the peak's prominence above the noise floor so a frame
            // packed with overtones does not dominate one with a clean triad.
            bins[class] += value - floor;
        }

        let norm = bins.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm > 0.0 {
            for value in &mut bins {
                *value /= norm;
            }
        }
        frames.push(bins);
        start += HOP_SIZE;
    }

    Chroma {
        frames,
        hop_seconds: HOP_SIZE as f32 / audio.sample_rate.max(1) as f32,
    }
}
