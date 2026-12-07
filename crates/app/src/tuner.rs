//! Live tuner state: keeps a window of microphone samples, runs the pitch
//! detector and smooths the reading so the needle settles instead of twitching.

use std::time::{Duration, Instant};

use chordai_core::tuner::{self, Reading};
use eframe::egui;

use crate::android::MicPermission;

/// Capture rate the Android recorder is opened at.
pub(crate) const SAMPLE_RATE: f32 = 44_100.0;
/// Samples the detector looks at: about 93 ms, long enough for the low E and
/// short enough that the note follows the hand.
const WINDOW: usize = 4096;
/// Detect a few times a second rather than on every frame; the difference
/// function is the most expensive thing on this screen.
const DETECT_EVERY: Duration = Duration::from_millis(90);
/// Let the needle fall once the string has stopped ringing.
const FALL_AFTER: Duration = Duration::from_millis(900);

/// One of the tunings the player can pick from, low string first.
pub(crate) struct TuningPreset {
    pub(crate) label: &'static str,
    pub(crate) notes: [&'static str; 6],
}

/// The tunings offered in the preset menu, matching the design lab.
pub(crate) const TUNINGS: [TuningPreset; 7] = [
    TuningPreset {
        label: "Standard",
        notes: ["E2", "A2", "D3", "G3", "B3", "E4"],
    },
    TuningPreset {
        label: "Drop D",
        notes: ["D2", "A2", "D3", "G3", "B3", "E4"],
    },
    TuningPreset {
        label: "Half Step Down",
        notes: ["Eb2", "Ab2", "Db3", "Gb3", "Bb3", "Eb4"],
    },
    TuningPreset {
        label: "Whole Step Down",
        notes: ["D2", "G2", "C3", "F3", "A3", "D4"],
    },
    TuningPreset {
        label: "Open G",
        notes: ["D2", "G2", "D3", "G3", "B3", "D4"],
    },
    TuningPreset {
        label: "Open D",
        notes: ["D2", "A2", "D3", "F#3", "A3", "D4"],
    },
    TuningPreset {
        label: "DADGAD",
        notes: ["D2", "A2", "D3", "G3", "A3", "D4"],
    },
];

/// A preset's open-string fundamentals, low to high.
pub(crate) fn frequencies(preset: usize) -> [f32; 6] {
    let preset = &TUNINGS[preset.min(TUNINGS.len() - 1)];
    preset.notes.map(frequency)
}

/// The note name without its octave, as the headstock labels show it.
pub(crate) fn note_letter(note: &str) -> &str {
    let end = note
        .find(|character: char| character.is_ascii_digit() || character == '-')
        .unwrap_or(note.len());
    &note[..end]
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

pub(crate) struct Tuner {
    pub(crate) mic: MicPermission,
    pub(crate) reading: Option<Reading>,
    /// The string the player picked to tune, or `None` for Auto.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) target: Option<usize>,
    /// Which tuning in [`TUNINGS`] is being used.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) preset: usize,
    /// Whether the preset menu is open.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) menu_open: bool,
    samples: Vec<f32>,
    /// When a note was last heard, so silence can clear the display.
    heard_at: Option<Instant>,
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
            preset: 0,
            #[cfg(not(feature = "revert-to-old-design"))]
            menu_open: false,
            samples: Vec::with_capacity(WINDOW),
            heard_at: None,
            cents: 0.0,
            #[cfg(not(feature = "revert-to-old-design"))]
            tuned: false,
            listening: false,
            last_detect: None,
            #[cfg(test)]
            frozen: false,
        }
    }

    /// Switch tuning. Any reading from the old strings no longer means
    /// anything, so it is cleared rather than mislabelled.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn set_preset(&mut self, preset: usize) {
        self.menu_open = false;
        let preset = preset.min(TUNINGS.len() - 1);
        if preset == self.preset {
            return;
        }
        self.preset = preset;
        self.reading = None;
        self.heard_at = None;
        self.cents = 0.0;
        self.tuned = false;
    }

    /// The open-string note names of the current tuning, low to high.
    #[cfg(not(feature = "revert-to-old-design"))]
    pub(crate) fn notes(&self) -> [&'static str; 6] {
        TUNINGS[self.preset.min(TUNINGS.len() - 1)].notes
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
        if due && self.samples.len() >= WINDOW / 2 {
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
        ctx.request_repaint_after(Duration::from_millis(60));
    }

    fn detect(&mut self) {
        let Some(pitch) = tuner::detect(&self.samples, SAMPLE_RATE) else {
            return;
        };
        // A barely periodic signal is usually a hand on the strings or the
        // room, not a note.
        if pitch.clarity < 0.35 {
            return;
        }
        #[cfg(not(feature = "revert-to-old-design"))]
        let frequencies = frequencies(self.preset);
        #[cfg(not(feature = "revert-to-old-design"))]
        let mut reading = match self.target {
            Some(index) => tuner::read_for_string_against(pitch, &frequencies, index),
            None => tuner::read_against(pitch, &frequencies),
        };
        #[cfg(feature = "revert-to-old-design")]
        let mut reading = tuner::read(pitch);
        if let Some(previous) = self.reading
            && previous.string == reading.string
        {
            // Heavier smoothing keeps the needle from twitching on a plucked
            // string; a new string still snaps straight to its reading.
            const NEEDLE_SMOOTHING: f32 = 0.8;
            self.cents =
                self.cents * NEEDLE_SMOOTHING + reading.cents * (1.0 - NEEDLE_SMOOTHING);
            reading.cents = self.cents;
        } else {
            self.cents = reading.cents;
        }
        #[cfg(not(feature = "revert-to-old-design"))]
        {
            let fresh = self
                .reading
                .is_none_or(|previous| previous.string != reading.string);
            self.settle(fresh, &reading);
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
        // last string lit when it reopens.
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

        let standard = frequencies(0);
        for (index, string) in chordai_core::tuner::STRINGS.iter().enumerate() {
            assert!((standard[index] - string.frequency).abs() < 0.01);
        }
        // Drop D drops only the low string.
        let drop_d = frequencies(1);
        assert!((drop_d[0] - 73.416).abs() < 0.05);
        assert!((drop_d[1] - standard[1]).abs() < 0.01);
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
}

