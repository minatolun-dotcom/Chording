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

pub(crate) struct Tuner {
    pub(crate) mic: MicPermission,
    pub(crate) reading: Option<Reading>,
    samples: Vec<f32>,
    /// When a note was last heard, so silence can clear the display.
    heard_at: Option<Instant>,
    /// Smoothed cents, so a slightly noisy reading does not shake the needle.
    cents: f32,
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
            samples: Vec::with_capacity(WINDOW),
            heard_at: None,
            cents: 0.0,
            listening: false,
            last_detect: None,
            #[cfg(test)]
            frozen: false,
        }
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
        let mut reading = tuner::read(pitch);
        if let Some(previous) = self.reading
            && previous.string == reading.string
        {
            self.cents = self.cents * 0.6 + reading.cents * 0.4;
            reading.cents = self.cents;
        } else {
            self.cents = reading.cents;
        }
        self.reading = Some(reading);
        self.heard_at = Some(Instant::now());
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
    }

    /// Whether the display has a note to show, and how far off it is.
    pub(crate) fn needle(&self) -> Option<(usize, f32)> {
        self.reading
            .map(|reading| (reading.string, reading.cents.clamp(-50.0, 50.0)))
    }
}
