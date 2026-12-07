//! Reference pitches for the tuner: a short plucked-string tone for the string
//! being tapped.

/// Play `frequency` Hz for a moment. Tapping again restarts the tone.
pub(crate) fn play(frequency: f32) {
    #[cfg(target_os = "android")]
    crate::android::play_tone(frequency);
    #[cfg(not(target_os = "android"))]
    desktop::play(frequency);
}

#[cfg(not(target_os = "android"))]
mod desktop {
    use std::f32::consts::TAU;

    const SAMPLE_RATE: u32 = 44_100;
    const SECONDS: f32 = 2.8;
    /// Peak amplitude, low enough that a second tap cannot clip the mix.
    const LEVEL: f32 = 0.34;

    /// Play the pluck on a background thread so the UI never waits on audio.
    pub(super) fn play(frequency: f32) {
        let samples = pluck(frequency);
        std::thread::spawn(move || {
            let Ok(stream) = rodio::OutputStreamBuilder::open_default_stream() else {
                log::warn!("could not open an audio output for the reference tone");
                return;
            };
            let sink = rodio::Sink::connect_new(stream.mixer());
            sink.append(rodio::buffer::SamplesBuffer::new(
                1,
                SAMPLE_RATE,
                samples,
            ));
            sink.sleep_until_end();
        });
    }

    /// Karplus–Strong: a short burst of filtered noise circulates in a delay
    /// line one period long, losing a little energy each pass. The result is a
    /// clean, click-free plucked string rather than a synthetic beep.
    pub(super) fn pluck(frequency: f32) -> Vec<f32> {
        let rate = SAMPLE_RATE as f32;
        let length = (rate * SECONDS) as usize;
        // The averaging loop runs half a sample short of this delay line.
        let period = ((rate / frequency) - 0.5).round().max(2.0) as usize;
        let generated = rate / (period as f32 - 0.5);
        let ratio = frequency / generated;

        // Plain strings are brighter than the wound bass strings.
        let brightness = if frequency < 140.0 {
            0.30
        } else if frequency < 220.0 {
            0.48
        } else {
            0.72
        };
        let mut line = vec![0.0f32; period];
        let mut noise = 0x2545_f491u32;
        let mut lowpass = 0.0;
        for sample in line.iter_mut() {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (noise >> 8) as f32 / 8_388_608.0 - 1.0;
            lowpass += brightness * (white - lowpass);
            *sample = lowpass;
        }

        let loss = 0.999_978f32;
        let mut raw = vec![0.0f32; length];
        let mut index = 0usize;
        for sample in raw.iter_mut() {
            let current = line[index];
            let next = line[(index + 1) % period];
            *sample = current;
            line[index] = (current + next) * 0.5 * loss;
            index = (index + 1) % period;
        }

        // Retune by the fraction the integer delay line left over, then take
        // the rumble out and soften the very top.
        let out_length = (length as f32 / ratio) as usize;
        let mut shaped: Vec<f32> = Vec::with_capacity(out_length);
        let highpass = 1.0 - (-TAU * 55.0 / rate).exp();
        let lowpass = 1.0 - (-TAU * 5_600.0 / rate).exp();
        let mut rumble_state = 0.0f32;
        let mut air_state = 0.0f32;
        for step in 0..out_length {
            let position = step as f32 * ratio;
            let floor = position.floor() as usize;
            let fraction = position - floor as f32;
            let left = raw.get(floor).copied().unwrap_or(0.0);
            let right = raw.get(floor + 1).copied().unwrap_or(left);
            let value = left + (right - left) * fraction;
            rumble_state += highpass * (value - rumble_state);
            let high = value - rumble_state;
            air_state += lowpass * (high - air_state);
            shaped.push(air_state);
        }

        let peak = shaped
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        let gain = if peak > 0.0 { LEVEL / peak } else { 0.0 };
        let fade_in = (rate * 0.003) as usize;
        let fade_out = (rate * 0.35) as usize;
        let total = shaped.len();
        shaped
            .into_iter()
            .enumerate()
            .map(|(step, sample)| {
                let mut value = sample * gain;
                if step < fade_in {
                    value *= step as f32 / fade_in as f32;
                }
                if step + fade_out > total {
                    value *= (total - step) as f32 / fade_out as f32;
                }
                value
            })
            .collect()
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::desktop::pluck;

    fn detected(samples: &[f32], rate: f32) -> f32 {
        let start = (rate * 0.2) as usize;
        let length = (rate * 0.3) as usize;
        let lowest = (rate / 500.0) as usize;
        let highest = (rate / 60.0) as usize;
        let mut best_lag = lowest;
        let mut best = f32::NEG_INFINITY;
        for lag in lowest..=highest {
            let mut sum = 0.0f32;
            for offset in 0..length {
                sum += samples[start + offset] * samples[start + offset + lag];
            }
            if sum > best {
                best = sum;
                best_lag = lag;
            }
        }
        rate / best_lag as f32
    }

    #[test]
    fn the_pluck_lands_on_the_string_pitch() {
        for frequency in [82.407, 110.0, 146.832, 195.998, 246.942, 329.628] {
            let samples = pluck(frequency);
            let heard = detected(&samples, 44_100.0);
            let cents = 1200.0 * (heard / frequency).log2();
            assert!(cents.abs() < 12.0, "{frequency} Hz came out at {heard} Hz");
        }
    }

    #[test]
    fn the_pluck_is_clean_and_does_not_clip() {
        let samples = pluck(110.0);
        assert!(samples.iter().all(|sample| sample.is_finite() && sample.abs() <= 0.341));
        assert!(samples.iter().any(|sample| sample.abs() > 0.2));
    }
}
