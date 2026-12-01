//! Pure Rust engine for the Chord ai RS app.

pub mod analysis;
pub mod audio;
pub mod dictionary;
pub mod library;
pub mod source;
pub mod theory;

pub use theory::{Analysis, Chord, ChordSegment, KeyInfo, Tuning};
