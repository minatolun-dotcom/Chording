//! Guitar tuner: pitch detection and string matching.
//!
//! The detector is YIN (a cumulative-mean-normalised difference function with
//! an absolute threshold). It is cheap enough to run on a phone every frame and
//! does not need a model file, which keeps the tuner in the same plain-DSP
//! world as the chord analysis.

/// Lowest frequency the detector will look for: a slack bass low E sits above it.
const MIN_HZ: f32 = 30.0;
/// Highest frequency the detector will look for: a sharp violin high E sits below it.
const MAX_HZ: f32 = 800.0;
/// YIN's absolute threshold: the first dip below this wins, which avoids the
/// octave-down errors a plain global minimum makes on a plucked string.
const THRESHOLD: f32 = 0.15;
/// Below this RMS the input is treated as room noise rather than a note.
const SILENCE_RMS: f32 = 0.005;
/// Highpass corner in Hz: removes DC offset and handling rumble before YIN.
const HIGHPASS_HZ: f32 = 50.0;

/// One open string, in standard tuning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuitarString {
    pub name: &'static str,
    pub octave: i32,
    pub frequency: f32,
}

/// Standard tuning, low to high.
pub const STRINGS: [GuitarString; 6] = [
    GuitarString {
        name: "E",
        octave: 2,
        frequency: 82.407,
    },
    GuitarString {
        name: "A",
        octave: 2,
        frequency: 110.0,
    },
    GuitarString {
        name: "D",
        octave: 3,
        frequency: 146.832,
    },
    GuitarString {
        name: "G",
        octave: 3,
        frequency: 195.998,
    },
    GuitarString {
        name: "B",
        octave: 3,
        frequency: 246.942,
    },
    GuitarString {
        name: "E",
        octave: 4,
        frequency: 329.628,
    },
];

/// The standard-tuning fundamentals, low to high.
pub const STANDARD_FREQUENCIES: [f32; 6] = [82.407, 110.0, 146.832, 195.998, 246.942, 329.628];

/// A detected pitch and how sure the detector is about it, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pitch {
    pub frequency: f32,
    pub clarity: f32,
}

/// How far the played note is from the nearest open string.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// Index into [`STRINGS`].
    pub string: usize,
    /// Offset from that string in cents: negative is flat, positive is sharp.
    pub cents: f32,
    pub frequency: f32,
    pub clarity: f32,
}

impl Reading {
    /// Close enough to call the string in tune.
    pub fn in_tune(&self) -> bool {
        self.cents.abs() <= 5.0
    }
}

/// Detect the fundamental of `samples` (mono, `sample_rate` Hz).
///
/// Returns `None` for silence or when no periodic signal stands out, so the UI
/// can let the needle fall instead of chasing noise.
pub fn detect(samples: &[f32], sample_rate: f32) -> Option<Pitch> {
    if sample_rate <= 0.0 || samples.len() < 1024 {
        return None;
    }
    // A window of this many samples is plenty for the low E and keeps the
    // difference function to a few million operations at 44.1 kHz.
    let window = samples.len().min(8192);
    let raw = &samples[..window];

    // One-pole DC blocker, like the reference worklet: `y[n] = a * (y[n-1] +
    // x[n] - x[n-1])`. It removes DC offset and handling rumble, which would
    // otherwise bias the difference function.
    let highpass = (-std::f32::consts::TAU * HIGHPASS_HZ / sample_rate).exp();
    let mut filtered = Vec::with_capacity(raw.len());
    let mut last_in = 0.0f32;
    let mut last_out = 0.0f32;
    for &sample in raw {
        let out = highpass * (last_out + sample - last_in);
        last_in = sample;
        last_out = out;
        filtered.push(out);
    }
    let samples = &filtered[..];

    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
    let rms = (samples
        .iter()
        .map(|sample| {
            let centred = sample - mean;
            centred * centred
        })
        .sum::<f32>()
        / samples.len() as f32)
        .sqrt();
    if rms < SILENCE_RMS {
        return None;
    }

    let min_tau = (sample_rate / MAX_HZ).floor().max(2.0) as usize;
    let max_tau = (sample_rate / MIN_HZ).ceil() as usize;
    let max_tau = max_tau.min(samples.len() / 2);
    if max_tau <= min_tau {
        return None;
    }

    // Difference function: how unlike the signal is shifted against itself.
    let mut difference = vec![0.0f32; max_tau + 1];
    for (tau, slot) in difference.iter_mut().enumerate().skip(1) {
        let limit = samples.len() - tau;
        let mut sum = 0.0;
        let left = &samples[..limit];
        let right = &samples[tau..tau + limit];
        for (a, b) in left.iter().zip(right) {
            let d = a - b;
            sum += d * d;
        }
        *slot = sum;
    }

    // Cumulative mean normalisation removes the pull toward short periods.
    let mut normalised = vec![0.0f32; max_tau + 1];
    let mut running = 0.0;
    for tau in 1..=max_tau {
        running += difference[tau];
        normalised[tau] = if running > 0.0 {
            difference[tau] * tau as f32 / running
        } else {
            1.0
        };
    }

    // First dip under the threshold, then follow it to its bottom.
    let mut chosen = None;
    let mut tau = min_tau;
    while tau <= max_tau {
        if normalised[tau] < THRESHOLD {
            while tau < max_tau && normalised[tau + 1] < normalised[tau] {
                tau += 1;
            }
            chosen = Some(tau);
            break;
        }
        tau += 1;
    }
    // A noisier signal may never dip below the threshold; fall back to the
    // lowest point so a soft pluck still settles on a note.
    let best = chosen
        .or_else(|| (min_tau..=max_tau).min_by(|a, b| normalised[*a].total_cmp(&normalised[*b])))?;

    // Parabolic interpolation around the chosen period, in samples.
    let refined = if best > min_tau && best < max_tau {
        let (left, centre, right) = (normalised[best - 1], normalised[best], normalised[best + 1]);
        let denominator = left - 2.0 * centre + right;
        let offset = if denominator.abs() > f32::EPSILON {
            0.5 * (left - right) / denominator
        } else {
            0.0
        };
        best as f32 + offset.clamp(-0.5, 0.5)
    } else {
        best as f32
    };
    if refined <= 0.0 {
        return None;
    }

    let frequency = sample_rate / refined;
    if !(MIN_HZ..=MAX_HZ).contains(&frequency) {
        return None;
    }
    let clarity = (1.0 - normalised[best]).clamp(0.0, 1.0);
    Some(Pitch { frequency, clarity })
}

/// Match a frequency to the nearest open string.
///
/// The comparison happens within one octave, so a harmonic or a note played an
/// octave up still points at the string being tuned.
pub fn read(pitch: Pitch) -> Reading {
    read_against(pitch, &STANDARD_FREQUENCIES)
}

/// Match a frequency to the nearest string of any tuning, in cents.
///
/// `targets` are the open-string fundamentals, low to high; the returned
/// reading indexes into them.
pub fn read_against(pitch: Pitch, targets: &[f32]) -> Reading {
    if targets.is_empty() {
        return read_against(pitch, &STANDARD_FREQUENCIES);
    }
    let mut best = 0;
    let mut best_cents = f32::INFINITY;
    let mut best_raw = f32::INFINITY;
    for (index, target) in targets.iter().enumerate() {
        let raw = cents_between(pitch.frequency, *target);
        let cents = fold(raw);
        // The two E strings are two octaves apart, so they fold onto the same
        // note. When that happens the octave the player is nearer to decides.
        let closer = cents.abs() < best_cents.abs() - 0.01
            || (cents.abs() - best_cents.abs()).abs() <= 0.01 && raw.abs() < best_raw.abs();
        if closer {
            best = index;
            best_cents = cents;
            best_raw = raw;
        }
    }
    Reading {
        string: best,
        cents: best_cents,
        frequency: pitch.frequency,
        clarity: pitch.clarity,
    }
}

/// Read the pitch against one chosen string, ignoring the others.
///
/// Used when the player picks a string by hand: the reading stays on that
/// string even when another one is nearer. Folding the interval into a single
/// octave keeps a harmonic (or a note played an octave up) reading as the same
/// string.
pub fn read_for_string(pitch: Pitch, string: usize) -> Reading {
    read_for_string_against(pitch, &STANDARD_FREQUENCIES, string)
}

/// Read the pitch against one chosen string of any tuning.
pub fn read_for_string_against(pitch: Pitch, targets: &[f32], string: usize) -> Reading {
    if targets.is_empty() {
        return read_for_string_against(pitch, &STANDARD_FREQUENCIES, string);
    }
    let index = string.min(targets.len() - 1);
    let target = targets[index];
    Reading {
        string: index,
        cents: fold(cents_between(pitch.frequency, target)),
        frequency: pitch.frequency,
        clarity: pitch.clarity,
    }
}

/// Distance between two frequencies in cents.
fn cents_between(frequency: f32, target: f32) -> f32 {
    1200.0 * (frequency / target).log2()
}

/// Fold an interval into the half-octave either side of zero.
fn fold(cents: f32) -> f32 {
    cents - 1200.0 * (cents / 1200.0).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f32, sample_rate: f32, seconds: f32) -> Vec<f32> {
        let count = (sample_rate * seconds) as usize;
        (0..count)
            .map(|i| {
                let phase = std::f32::consts::TAU * frequency * i as f32 / sample_rate;
                phase.sin() * 0.35
            })
            .collect()
    }

    #[test]
    fn detects_the_open_strings() {
        for string in STRINGS {
            let samples = tone(string.frequency, 44_100.0, 0.1);
            let pitch = detect(&samples, 44_100.0).expect("a plain tone is a pitch");
            assert!(
                (pitch.frequency - string.frequency).abs() < 0.6,
                "{} was heard as {}",
                string.frequency,
                pitch.frequency
            );
            let reading = read(pitch);
            assert_eq!(
                reading.string,
                STRINGS.iter().position(|s| *s == string).unwrap()
            );
            assert!(reading.cents.abs() < 5.0, "{} cents off", reading.cents);
        }
    }

    #[test]
    fn harmonic_rich_note_keeps_its_fundamental() {
        // A plucked string is not a sine: the second and third harmonics are
        // often louder than the fundamental, and the reading must not jump an
        // octave up.
        let sample_rate = 44_100.0;
        let fundamental = 110.0;
        let samples: Vec<f32> = (0..4410)
            .map(|i| {
                let t = i as f32 / sample_rate;
                let phase = std::f32::consts::TAU * fundamental * t;
                (phase.sin() * 0.2 + (2.0 * phase).sin() * 0.3 + (3.0 * phase).sin() * 0.25) * 0.6
            })
            .collect();
        let pitch = detect(&samples, sample_rate).expect("a note");
        assert!(
            (pitch.frequency - fundamental).abs() < 1.0,
            "heard {}",
            pitch.frequency
        );
        assert_eq!(read(pitch).string, 1);
    }

    #[test]
    fn silence_is_not_a_note() {
        assert!(detect(&[0.0; 4096], 44_100.0).is_none());
        // A whisper of noise should not move the needle either.
        let noise: Vec<f32> = (0..4096)
            .map(|i| ((i as f32 * 12.9898).sin() * 43758.547).fract() * 0.0005)
            .collect();
        assert!(detect(&noise, 44_100.0).is_none());
    }

    #[test]
    fn a_chosen_string_is_read_against_itself() {
        let sharp = Pitch {
            frequency: 110.0 * 2f32.powf(30.0 / 1200.0),
            clarity: 0.9,
        };
        let reading = read_for_string(sharp, 1);
        assert_eq!(reading.string, 1);
        assert!((reading.cents - 30.0).abs() < 0.1);

        // An octave harmonic of the chosen string still reads in tune.
        let harmonic = read_for_string(
            Pitch {
                frequency: 220.0,
                clarity: 0.9,
            },
            1,
        );
        assert_eq!(harmonic.string, 1);
        assert!(harmonic.cents.abs() < 0.1);
    }

    #[test]
    fn a_drop_d_tuning_reads_against_its_own_strings() {
        // D2, A2, D3, G3, B3, E4: the low string is a whole step below standard.
        let drop_d = [73.416, 110.0, 146.832, 195.998, 246.942, 329.628];
        let pitch = Pitch {
            frequency: 73.416,
            clarity: 0.9,
        };
        let reading = read_against(pitch, &drop_d);
        assert_eq!(reading.string, 0);
        assert!(reading.in_tune());
        // Standard tuning has no low D, so the same pitch folds to the octave
        // D string instead; the chosen tuning is what makes it the low string.
        assert_ne!(read(pitch).string, 0);
    }

    #[test]
    fn read_reports_cents_and_matches_the_near_string() {
        let sharp = read(Pitch {
            frequency: 110.0 * 2f32.powf(20.0 / 1200.0),
            clarity: 0.9,
        });
        assert_eq!(sharp.string, 1);
        assert!((sharp.cents - 20.0).abs() < 0.1);
        assert!(!sharp.in_tune());

        let flat = read(Pitch {
            frequency: 329.628 * 2f32.powf(-3.0 / 1200.0),
            clarity: 0.9,
        });
        assert_eq!(flat.string, 5);
        assert!(flat.in_tune());

        // A harmonic an octave above the A string still points at that string.
        let harmonic = read(Pitch {
            frequency: 220.0,
            clarity: 0.9,
        });
        assert_eq!(harmonic.string, 1);
        assert!(harmonic.cents.abs() < 0.1);
    }
}
