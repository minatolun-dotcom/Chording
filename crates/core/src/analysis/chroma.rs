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
/// Bass roots sit well below the harmonic chroma's range. A longer window is
/// used down here so neighbouring low notes stay apart: at 44.1 kHz this is
/// 5.4 Hz per bin, enough to separate a root from its relative minor or fifth.
const BASS_FFT_SIZE: usize = 8192;
const BASS_MIN_FREQUENCY: f32 = 40.0;
const BASS_MAX_FREQUENCY: f32 = 250.0;

/// L2-normalised semitone energies, one frame per hop.
#[derive(Debug, Clone)]
pub struct Chroma {
    pub frames: Vec<[f32; 12]>,
    /// Harmonic profile of the side channel (L - R). Centre-panned lead vocals
    /// cancel here, so it can tell a sung third from an instrument's. Empty
    /// for mono sources and synthetic test audio.
    pub side: Vec<[f32; 12]>,
    /// Low-band profile from the same frames, used to tell a chord from its
    /// relative major/minor. Empty when only harmonic chroma was supplied.
    pub bass: Vec<[f32; 12]>,
    pub hop_seconds: f32,
    /// Seconds from the frame index time to the centre of its analysis
    /// window. A real FFT frame is centred half a window after it starts, so
    /// its harmony describes that later moment. Synthetic frames are point
    /// samples and keep this at zero.
    pub center_offset: f32,
}

impl Chroma {
    /// Time in seconds of the centre of one analysis frame.
    pub fn frame_time(&self, index: usize) -> f32 {
        index as f32 * self.hop_seconds + self.center_offset
    }

    /// End of the analysed audio, in seconds.
    pub fn duration(&self) -> f32 {
        self.frames.len() as f32 * self.hop_seconds + self.center_offset
    }

    /// Frame used to score chord quality, with a sung third discounted.
    ///
    /// A lead vocal is centre panned, so it cancels in the side channel while
    /// the instruments do not. When a pitch class is loud in the centre but
    /// missing from the side, and it would act as the third of a triad whose
    /// root is sounding, it is likely a held melody note rather than the chord
    /// tone. Discounting it stops a ringing vocal from turning a major or
    /// power chord into a minor one. The root and fifth are left alone: the
    /// melody covering those does not change the chord's quality.
    pub fn chord_frame(&self, index: usize) -> [f32; 12] {
        let mut frame = self.frames[index];
        if self.side.len() != self.frames.len() {
            return frame;
        }
        let Some(side) = self.side.get(index) else {
            return frame;
        };
        let mono_max = frame.iter().copied().fold(0.0f32, f32::max);
        let side_max = side.iter().copied().fold(0.0f32, f32::max);
        if mono_max <= 0.0 || side_max <= 1e-6 {
            return frame;
        }
        let mut discounted = false;
        for root in 0..12 {
            if frame[root] < mono_max * 0.30 {
                continue;
            }
            for third in [(root + 3) % 12, (root + 4) % 12] {
                if frame[third] >= mono_max * 0.20 && side[third] < side_max * 0.10 {
                    frame[third] *= 0.4;
                    discounted = true;
                }
            }
        }
        if discounted {
            let norm = frame.iter().map(|value| value * value).sum::<f32>().sqrt();
            if norm > 0.0 {
                for value in &mut frame {
                    *value /= norm;
                }
            }
        }
        frame
    }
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
    let bass_fft = planner.plan_fft_forward(BASS_FFT_SIZE);
    let bass_window: Vec<f32> = (0..BASS_FFT_SIZE)
        .map(|i| {
            0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (BASS_FFT_SIZE - 1) as f32).cos()
        })
        .collect();

    let frames = harmonic_frames(&audio.samples, audio.sample_rate, fft.as_ref(), &window);
    // The side signal is only consulted for chord quality; key, tempo, and the
    // bass profile stay on the mono downmix, which keeps the centred kick and
    // bass that the side channel cancels.
    let side = if audio.side.len() == audio.samples.len() {
        harmonic_frames(&audio.side, audio.sample_rate, fft.as_ref(), &window)
    } else {
        Vec::new()
    };

    // Bass notes change slower than the frame rate, but the longer window
    // must stay centred on the frame it describes. Updating every second hop
    // keeps the low band close to the harmonic frame without paying for an
    // 8192-point FFT on every hop.
    let bass_stride = 2usize;
    let mut last_bass = [0.0f32; 12];
    let mut bass_frames = Vec::with_capacity(frames.len());
    for index in 0..frames.len() {
        if index % bass_stride == 0 {
            let center = index as isize * HOP_SIZE as isize + (FFT_SIZE / 2) as isize;
            let start = center - (BASS_FFT_SIZE / 2) as isize;
            last_bass = bass_chroma(audio, start, &bass_window, bass_fft.as_ref());
        }
        bass_frames.push(last_bass);
    }

    let hop_seconds = HOP_SIZE as f32 / audio.sample_rate.max(1) as f32;
    Chroma {
        frames,
        side,
        bass: bass_frames,
        hop_seconds,
        center_offset: (FFT_SIZE / 2) as f32 / audio.sample_rate.max(1) as f32,
    }
}

/// Peak-picked pitch class profile for one signal.
fn harmonic_frames(
    signal: &[f32],
    sample_rate: u32,
    fft: &dyn rustfft::Fft<f32>,
    window: &[f32],
) -> Vec<[f32; 12]> {
    let mut frames = Vec::new();
    let mut buffer: Vec<Complex<f32>> = vec![Complex::new(0.0, 0.0); FFT_SIZE];
    let mut start = 0;
    while start + FFT_SIZE <= signal.len() {
        for (i, slot) in buffer.iter_mut().enumerate() {
            *slot = Complex::new(signal[start + i] * window[i], 0.0);
        }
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
            let frequency = k as f32 * sample_rate as f32 / FFT_SIZE as f32;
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
    frames
}

/// Low-band pitch classes for one frame: peak-picked like the harmonic chroma,
/// but restricted to the octaves where bass roots live.
fn bass_chroma(
    audio: &Audio,
    start: isize,
    window: &[f32],
    fft: &dyn rustfft::Fft<f32>,
) -> [f32; 12] {
    let mut buffer: Vec<Complex<f32>> = (0..BASS_FFT_SIZE)
        .map(|i| {
            let source = start + i as isize;
            let sample = if source >= 0 {
                audio.samples.get(source as usize).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            Complex::new(sample * window[i], 0.0)
        })
        .collect();
    fft.process(&mut buffer);

    let magnitudes: Vec<f32> = buffer[..BASS_FFT_SIZE / 2]
        .iter()
        .map(|value| (1.0 + value.norm()).ln())
        .collect();
    let loudest = magnitudes.iter().copied().fold(0.0f32, f32::max);
    let floor = (1.0 + loudest.exp_m1() * PEAK_FLOOR).ln();

    let mut bins = [0.0f32; 12];
    for k in 1..magnitudes.len().saturating_sub(1) {
        let frequency = k as f32 * audio.sample_rate as f32 / BASS_FFT_SIZE as f32;
        if !(BASS_MIN_FREQUENCY..=BASS_MAX_FREQUENCY).contains(&frequency) {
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
        bins[class] += value - floor;
    }

    let norm = bins.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for value in &mut bins {
            *value /= norm;
        }
    }
    bins
}
