//! Live tuner state: keeps a window of microphone samples, runs the pitch
//! detector and smooths the reading so the needle settles instead of twitching.
//!
//! The smoothing pipeline follows open-guitar-tuner: a clarity gate, a median
//! of five frequency estimates, then an adaptive cents smoother that damps
//! small wobbles hard and lets real jumps through.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use chordai_core::tuner::{self, Pitch, Reading};
use eframe::egui;

use crate::android::MicPermission;

/// Capture rate the Android recorder is opened at.
pub(crate) const SAMPLE_RATE: f32 = 44_100.0;
/// Samples the detector looks at: about 93 ms, enough for the low bass E and
/// short enough that the note still follows the hand.
const WINDOW: usize = 4096;
/// Detect at least this often; the difference function is the most expensive
/// thing on this screen.
const DETECT_EVERY: Duration = Duration::from_millis(50);
/// Let the readout go idle once the string has stopped ringing.
const FALL_AFTER: Duration = Duration::from_millis(400);
/// Estimates below this clarity are discarded rather than displayed.
const CLARITY_GATE: f32 = 0.85;
/// Frequency estimates kept by the median filter.
const MEDIAN_SAMPLES: usize = 5;
/// Adaptive cents smoother: heavy damping for small moves, fast tracking for
/// real jumps, with `knee` the deviation where it reaches full speed.
const SMOOTH_SLOW: f32 = 0.08;
const SMOOTH_FAST: f32 = 0.55;
const SMOOTH_KNEE: f32 = 15.0;

/// One of the tunings the player can pick from, low string first.
pub(crate) struct TuningPreset {
    pub(crate) label: &'static str,
    pub(crate) notes: &'static [&'static str],
}

/// Which picker menu is open above the controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TunerMenu {
    Instruments,
    Tunings,
}

/// One instrument and the tunings it offers.
pub(crate) struct Instrument {
    pub(crate) label: &'static str,
    pub(crate) tunings: &'static [TuningPreset],
}

/// The instruments offered in the picker, guitar first.
pub(crate) const INSTRUMENTS: [Instrument; 4] = [
    Instrument {
        label: "Guitar",
        tunings: &[
            TuningPreset {
                label: "Standard",
                notes: &["E2", "A2", "D3", "G3", "B3", "E4"],
            },
            TuningPreset {
                label: "Drop D",
                notes: &["D2", "A2", "D3", "G3", "B3", "E4"],
            },
            TuningPreset {
                label: "Half Step Down",
                notes: &["Eb2", "Ab2", "Db3", "Gb3", "Bb3", "Eb4"],
            },
            TuningPreset {
                label: "Whole Step Down",
                notes: &["D2", "G2", "C3", "F3", "A3", "D4"],
            },
            TuningPreset {
                label: "Open G",
                notes: &["D2", "G2", "D3", "G3", "B3", "D4"],
            },
            TuningPreset {
                label: "Open D",
                notes: &["D2", "A2", "D3", "F#3", "A3", "D4"],
            },
            TuningPreset {
                label: "DADGAD",
                notes: &["D2", "A2", "D3", "G3", "A3", "D4"],
            },
        ],
    },
    Instrument {
        label: "Bass",
        tunings: &[
            TuningPreset {
                label: "Standard",
                notes: &["E1", "A1", "D2", "G2"],
            },
            TuningPreset {
                label: "Drop D",
                notes: &["D1", "A1", "D2", "G2"],
            },
            TuningPreset {
                label: "Half Step Down",
                notes: &["Eb1", "Ab1", "Db2", "Gb2"],
            },
        ],
    },
    Instrument {
        label: "Ukulele",
        tunings: &[
            TuningPreset {
                label: "Standard",
                notes: &["G4", "C4", "E4", "A4"],
            },
            TuningPreset {
                label: "Low G",
                notes: &["G3", "C4", "E4", "A4"],
            },
            TuningPreset {
                label: "D Tuning",
                notes: &["A4", "D4", "F#4", "B4"],
            },
        ],
    },
    Instrument {
        label: "Violin",
        tunings: &[TuningPreset {
            label: "Standard",
            notes: &["G3", "D4", "A4", "E5"],
        }],
    },
];

/// The open-string fundamentals of one instrument's tuning, low to high.
pub(crate) fn frequencies(instrument: usize, preset: usize) -> Vec<f32> {
    let instrument = &INSTRUMENTS[instrument.min(INSTRUMENTS.len() - 1)];
    let tuning = &instrument.tunings[preset.min(instrument.tunings.len() - 1)];
    tuning.notes.iter().map(|note| frequency(note)).collect()
}

/// The note name without its octave, as the string labels show it.
pub(crate) fn note_letter(note: &str) -> &str {
    let end = note
        .find(|character: char| character.is_ascii_digit() || character == '-')
        .unwrap_or(note.len());
    &note[..end]
}

/// The octave of a note name such as `A2` or `F#3`.
#[cfg(not(feature = "revert-to-old-design"))]
pub(crate) fn note_octave(note: &str) -> &str {
    let split = note
        .find(|character: char| character.is_ascii_digit() || character == '-')
        .unwrap_or(note.len());
    &note[split..]
}

/// Equal-tempered frequency of a note such as `A2` or `F#3`, A4 = 440 Hz.
pub(crate) fn frequency(note: &str) -> f32 {
    let split = note
        .find(|character: char| character.is_ascii_digit() || character == '-')
        .unwrap_or(note.len());
    let (name, octave) = note.split_at(split);
    let semitone = match name {
        "C" => 0,
        "C#" | "Db" => 1,
        "D" => 2,
        "D#" | "Eb" => 3,
        "E" => 4,
        "F" => 5,
        "F#" | "Gb" => 6,
        "G" => 7,
        "G#" | "Ab" => 8,
        "A" => 9,
        "A#" | "Bb" => 10,
        _ => 11,
    };
    let octave: i32 = octave.parse().unwrap_or(4);
    let midi = (octave + 1) * 12 + semitone;
    440.0 * 2f32.powf((midi - 69) as f32 / 12.0)
}

/// Median of the last few frequency estimates. It runs on frequency, before
/// any string is chosen, so one octave-out frame at a pluck's attack cannot
/// drag the reading onto the wrong string.
struct MedianFilter {
    values: VecDeque<f32>,
}

impl MedianFilter {
    fn new() -> Self {
        Self {
            values: VecDeque::with_capacity(MEDIAN_SAMPLES),
        }
    }

    /// Push one estimate; returns the median once the window is full.
    fn push(&mut self, value: f32) -> Option<f32> {
        if self.values.len() == MEDIAN_SAMPLES {
            self.values.pop_front();
        }
        self.values.push_back(value);
        if self.values.len() < MEDIAN_SAMPLES {
            return None;
        }
        let mut sorted: [f32; MEDIAN_SAMPLES] = std::array::from_fn(|i| self.values[i]);
        sorted.sort_by(f32::total_cmp);
        Some(sorted[MEDIAN_SAMPLES / 2])
    }

    fn reset(&mut self) {
        self.values.clear();
    }
}

/// Adaptive smoothing on cents: small wobbles are damped hard, real jumps pass
/// through almost immediately. Cents, not hertz, so `knee` means the same
/// thing on every string.
struct CentsSmoother {
    value: Option<f32>,
}

impl CentsSmoother {
    fn new() -> Self {
        Self { value: None }
    }

    fn push(&mut self, value: f32) -> f32 {
        let Some(current) = self.value else {
            self.value = Some(value);
            return value;
        };
        let deviation = (value - current).abs();
        let blend = (deviation / SMOOTH_KNEE).clamp(0.0, 1.0);
        let alpha = SMOOTH_SLOW + (SMOOTH_FAST - SMOOTH_SLOW) * blend;
        let next = current + alpha * (value - current);
        self.value = Some(next);
        next
    }

    fn reset(&mut self) {
        self.value = None;
    }
}

pub(crate) struct Tuner {
    pub(crate) mic: MicPermission,
    pub(crate) reading: Option<Reading>,
    /// The string the player picked to tune, or `None` for Auto.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) target: Option<usize>,
    /// The string shown last, so the readout stays on it while silent.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) last_string: Option<usize>,
    /// Which instrument in [`INSTRUMENTS`] is being used.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) instrument: usize,
    /// Which tuning of that instrument is being used.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) preset: usize,
    /// Which picker menu is open, if any.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) menu: Option<TunerMenu>,
    samples: Vec<f32>,
    /// When a note was last heard, so silence can clear the display.
    heard_at: Option<Instant>,
    median: MedianFilter,
    smoother: CentsSmoother,
    /// Smoothed cents, so a slightly noisy reading does not shake the needle.
    cents: f32,
    /// Whether the reading was already in tune, so the haptic tick fires once
    /// per string instead of on every detection.
    #[cfg(not(feature = "revert-to-old-design"))]
    tuned: bool,
    listening: bool,
    last_detect: Option<Instant>,
    /// Stills set this to show a live tuner without a microphone.
    #[cfg(test)]
    pub(crate) frozen: bool,
}

impl Tuner {
    pub(crate) fn new() -> Self {
        Self {
            mic: crate::android::mic_permission(),
            reading: None,
            #[cfg(not(feature = "revert-to-old-design"))]
            target: None,
            #[cfg(not(feature = "revert-to-old-design"))]
            last_string: None,
            #[cfg(not(feature = "revert-to-old-design"))]
            instrument: 0,
            #[cfg(not(feature = "revert-to-old-design"))]
            preset: 0,
            #[cfg(not(feature = "revert-to-old-design"))]
            menu: None,
            samples: Vec::with_capacity(WINDOW),
            heard_at: None,
            median: MedianFilter::new(),
            smoother: CentsSmoother::new(),
            cents: 0.0,
            #[cfg(not(feature = "revert-to-old-design"))]
            tuned: false,
            listening: false,
            last_detect: None,
            #[cfg(test)]
            frozen: false,
        }
    }

    /// Switch instrument. Its first tuning is selected and the old reading is
    /// cleared, since strings from another instrument mean nothing here.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn set_instrument(&mut self, instrument: usize) {
        self.menu = None;
        let instrument = instrument.min(INSTRUMENTS.len() - 1);
        if instrument == self.instrument {
            return;
        }
        self.instrument = instrument;
        self.preset = 0;
        self.reset_reading();
    }

    /// Switch tuning. Any reading from the old strings no longer means
    /// anything, so it is cleared rather than mislabelled.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn set_preset(&mut self, preset: usize) {
        self.menu = None;
        let count = self.tunings().len();
        let preset = preset.min(count - 1);
        if preset == self.preset {
            return;
        }
        self.preset = preset;
        self.reset_reading();
    }

    /// Clear the readout and filters after the strings change.
    #[cfg(not(feature = "revert-to-old-design"))]
    fn reset_reading(&mut self) {
        self.target = None;
        self.reading = None;
        self.last_string = None;
        self.heard_at = None;
        self.cents = 0.0;
        self.tuned = false;
        self.median.reset();
        self.smoother.reset();
    }

    /// Pin a string, or pass `None` to return to Auto. The filters restart so
    /// the new string starts from a clean reading instead of the old one.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn select(&mut self, target: Option<usize>) {
        let last = self.notes().len().saturating_sub(1);
        self.target = target.map(|index| index.min(last));
        self.reading = None;
        self.heard_at = None;
        self.cents = 0.0;
        self.tuned = false;
        self.median.reset();
        self.smoother.reset();
    }

    /// Reset the page state when the tab is left, so the next visit listens
    /// again as before.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn leave(&mut self) {
        self.menu = None;
        self.stop();
    }

    /// The tunings of the current instrument.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn tunings(&self) -> &'static [TuningPreset] {
        INSTRUMENTS[self.instrument.min(INSTRUMENTS.len() - 1)].tunings
    }

    /// The open-string note names of the current tuning, low to high.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn notes(&self) -> &'static [&'static str] {
        let tunings = self.tunings();
        tunings[self.preset.min(tunings.len() - 1)].notes
    }

    /// Keep the microphone and the reading in step with the open page.
    pub(crate) fn tick(&mut self, ctx: &egui::Context) {
        #[cfg(test)]
        if self.frozen {
            return;
        }
        self.mic = crate::android::mic_permission();
        if self.mic != MicPermission::Granted {
            self.stop();
            return;
        }
        if !self.listening {
            match crate::android::mic_start(SAMPLE_RATE as i32) {
                Ok(()) => {
                    self.listening = true;
                    self.samples.clear();
                }
                Err(reason) => {
                    log::warn!("could not open the microphone: {reason}");
                    self.mic = MicPermission::Denied;
                    return;
                }
            }
        }

        crate::android::mic_drain(&mut self.samples);
        if self.samples.len() > WINDOW {
            let excess = self.samples.len() - WINDOW;
            self.samples.drain(..excess);
        }
        let due = self
            .last_detect
            .is_none_or(|last| last.elapsed() >= DETECT_EVERY);
        if due && self.samples.len() >= WINDOW {
            self.last_detect = Some(Instant::now());
            self.detect();
        }

        if self.heard_at.is_some_and(|at| at.elapsed() > FALL_AFTER) {
            self.reading = None;
            self.heard_at = None;
            self.cents = 0.0;
            #[cfg(not(feature = "revert-to-old-design"))]
            {
                // The string has stopped ringing, so the next pluck in tune
                // should tick again.
                self.tuned = false;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    }

    fn detect(&mut self) {
        let Some(pitch) = tuner::detect(&self.samples, SAMPLE_RATE) else {
            return;
        };
        // A barely periodic signal is usually a hand on the strings or the
        // room, not a note.
        if pitch.clarity < CLARITY_GATE {
            return;
        }
        // Reject isolated octave-out frames before they can pick a string.
        let Some(frequency) = self.median.push(pitch.frequency) else {
            return;
        };
        let pitch = Pitch {
            frequency,
            clarity: pitch.clarity,
        };
        #[cfg(not(feature = "revert-to-old-design"))]
        let targets = frequencies(self.instrument, self.preset);
        #[cfg(not(feature = "revert-to-old-design"))]
        let mut reading = match self.target {
            Some(index) => tuner::read_for_string_against(pitch, &targets, index),
            None => tuner::read_against(pitch, &targets),
        };
        #[cfg(feature = "revert-to-old-design")]
        let mut reading = tuner::read(pitch);

        // Switching strings is a jump, not a drift; carrying the old smoothing
        // state across would make the marker sweep between them.
        let switched = self
            .reading
            .is_some_and(|previous| previous.string != reading.string);
        if switched {
            self.smoother.reset();
        }
        self.cents = self.smoother.push(reading.cents);
        reading.cents = self.cents;

        #[cfg(not(feature = "revert-to-old-design"))]
        {
            let fresh = self
                .reading
                .is_none_or(|previous| previous.string != reading.string);
            self.settle(fresh, &reading);
            self.last_string = Some(reading.string);
        }
        self.reading = Some(reading);
        self.heard_at = Some(Instant::now());
    }

    /// Tick once as a string enters the in-tune zone. Ten cents of hysteresis
    /// keeps a reading that jitters around the edge from buzzing over and over.
    #[cfg(not(feature = "revert-to-old-design"))]
    fn settle(&mut self, fresh: bool, reading: &Reading) {
        if fresh {
            self.tuned = false;
        }
        if reading.in_tune() {
            if !self.tuned {
                crate::android::haptic_tap();
                self.tuned = true;
            }
        } else if reading.cents.abs() > 10.0 {
            self.tuned = false;
        }
    }

    pub(crate) fn stop(&mut self) {
        if self.listening {
            crate::android::mic_stop();
            self.listening = false;
            self.last_detect = None;
        }
        self.samples.clear();
        // Nothing is being heard once the page closes, so do not leave the
        // last reading lit when it reopens.
        self.reading = None;
        self.heard_at = None;
        #[cfg(not(feature = "revert-to-old-design"))]
        {
            self.tuned = false;
        }
    }
}

#[cfg(all(test, not(feature = "revert-to-old-design")))]
mod tests {
    use super::*;

    fn reading(string: usize, cents: f32) -> Reading {
        Reading {
            string,
            cents,
            frequency: 110.0,
            clarity: 0.9,
        }
    }

    #[test]
    fn the_presets_carry_their_notes() {
        assert!((frequency("A2") - 110.0).abs() < 0.01);
        assert!((frequency("D2") - 73.416).abs() < 0.05);
        assert!((frequency("F#3") - 185.0).abs() < 0.05);
        assert_eq!(note_letter("F#3"), "F#");
        assert_eq!(note_letter("Eb2"), "Eb");
        assert_eq!(note_octave("F#3"), "3");

        let standard = frequencies(0, 0);
        for (index, string) in chordai_core::tuner::STRINGS.iter().enumerate() {
            assert!((standard[index] - string.frequency).abs() < 0.01);
        }
        // Drop D drops only the low string.
        let drop_d = frequencies(0, 1);
        assert!((drop_d[0] - 73.416).abs() < 0.05);
        assert!((drop_d[1] - standard[1]).abs() < 0.01);

        // Bass standard starts at E1; violin standard tops out at E5.
        let bass = frequencies(1, 0);
        assert_eq!(bass.len(), 4);
        assert!((bass[0] - 41.203).abs() < 0.05);
        let violin = frequencies(3, 0);
        assert_eq!(violin.len(), 4);
        assert!((violin[3] - 659.255).abs() < 0.05);
    }

    #[test]
    fn switching_instrument_resets_preset_and_pin() {
        let mut tuner = Tuner::new();
        tuner.set_preset(1);
        tuner.select(Some(5));
        tuner.set_instrument(2);
        assert_eq!(tuner.instrument, 2);
        assert_eq!(tuner.preset, 0);
        assert_eq!(tuner.target, None);
        assert_eq!(tuner.notes().len(), 4);
    }

    #[test]
    fn the_haptic_rearms_only_after_leaving_the_zone() {
        let mut tuner = Tuner::new();
        tuner.settle(true, &reading(1, 1.0));
        assert!(tuner.tuned);
        // Jitter just outside the zone keeps the tick quiet.
        tuner.settle(false, &reading(1, 8.0));
        assert!(tuner.tuned);
        // A clear miss re-arms it, so the next pass ticks again.
        tuner.settle(false, &reading(1, 20.0));
        assert!(!tuner.tuned);
        // A different string re-arms it too.
        tuner.settle(true, &reading(2, 0.0));
        assert!(tuner.tuned);
    }

    #[test]
    fn the_median_ignores_one_octave_out_frame() {
        let mut median = MedianFilter::new();
        for value in [110.0, 109.9, 220.0, 110.1, 110.0] {
            let _ = median.push(value);
        }
        assert_eq!(median.push(110.0), Some(110.0));
    }
}
