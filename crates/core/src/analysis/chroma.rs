use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

use crate::audio::Audio;

const FFT_SIZE: usize = 4096;
const HOP_SIZE: usize = 1024;

/// L2-normalised semitone energies, one frame per hop.
#[derive(Debug, Clone)]
pub struct Chroma {
    pub frames: Vec<[f32; 12]>,
    pub hop_seconds: f32,
}

/// Compute a constant-Q-like chromagram by folding FFT bin magnitudes into
/// semitone classes. Implemented with a fixed 4096-point Hann-window FFT.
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

        let mut bins = [0.0f32; 12];
        for (k, value) in buffer.iter().enumerate().take(FFT_SIZE / 2).skip(1) {
            let frequency = k as f32 * audio.sample_rate as f32 / FFT_SIZE as f32;
            if frequency < 40.0 || frequency > 5000.0 {
                continue;
            }
            let midi = 69.0 + 12.0 * (frequency / 440.0).log2();
            let class = (midi.round() as i32).rem_euclid(12) as usize;
            bins[class] += value.norm();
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
