//! Pure Rust engine for the Chording app.

pub mod analysis;
pub mod audio;
pub mod dictionary;
pub mod library;
pub mod source;
pub mod stems;
pub mod theory;
pub mod tuner;

pub use theory::{Analysis, Chord, ChordSegment, KeyInfo, Tuning};
