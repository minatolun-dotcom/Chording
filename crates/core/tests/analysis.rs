use chordai_core::analysis::{ChordComplexity, analyze, analyze_with, chroma, key, tempo};
use chordai_core::audio::{Audio, from_pcm};

const RATE: u32 = 44_100;

fn sine_mix(frequencies: &[f32], seconds: f32) -> Audio {
    let count = (RATE as f32 * seconds) as usize;
    let samples = (0..count)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            frequencies
                .iter()
                .map(|f| (t * 2.0 * std::f32::consts::PI * f).sin())
                .sum::<f32>()
                / frequencies.len() as f32
        })
        .collect();
    from_pcm(samples, RATE)
}

#[test]
fn synthetic_major_chord_is_detected() {
    let audio = sine_mix(&[261.63, 329.63, 392.00], 3.0);
    let analysis = analyze(&audio);
    assert!(!analysis.segments.is_empty());
    assert!(
        analysis.segments.iter().any(|s| s.chord == "C"),
        "segments were {:?}",
        analysis.segments
    );
}

#[test]
fn silent_audio_is_empty() {
    let analysis = analyze(&from_pcm(vec![0.0; RATE as usize], RATE));
    assert!(analysis.segments.is_empty());
    assert!(analysis.key.is_none());
    assert!(analysis.bpm.is_none());
}

#[test]
fn short_audio_is_handled() {
    let analysis = analyze(&from_pcm(vec![0.0; 100], RATE));
    assert!(analysis.segments.is_empty());
    assert!(analysis.key.is_none());
    assert!(analysis.bpm.is_none());
}

#[test]
fn major_key_inference() {
    // A C-major arpeggio: C4, E4, G4, C5 in sequence.
    let notes = [261.63f32, 329.63, 392.00, 523.25];
    let mut samples = Vec::new();
    for note in notes.iter().cycle().take(8) {
        let len = RATE as usize / 2;
        samples.extend(
            (0..len)
                .map(|i| {
                    let t = i as f32 / RATE as f32;
                    (t * 2.0 * std::f32::consts::PI * note).sin()
                })
                .collect::<Vec<_>>(),
        );
    }
    let audio = from_pcm(samples, RATE);
    let detected = key::detect(&chroma::compute(&audio));
    assert_eq!(detected.as_deref(), Some("C"));
}

fn click_track() -> Audio {
    click_track_at(120.0, 8.0)
}

fn click_track_at(bpm: f32, seconds: f32) -> Audio {
    let beat = 60.0 / bpm;
    let mut samples = vec![0.0f32; (RATE as f32 * seconds) as usize];
    let mut time = 0.0f32;
    while time < seconds {
        let start = (time * RATE as f32) as usize;
        for offset in 0..200 {
            if let Some(sample) = samples.get_mut(start + offset) {
                *sample = 1.0 - offset as f32 / 200.0;
            }
        }
        time += beat;
    }
    from_pcm(samples, RATE)
}

fn add_click(samples: &mut [f32], time: f32, amplitude: f32, length: usize) {
    let start = (time * RATE as f32) as usize;
    for offset in 0..length {
        if let Some(sample) = samples.get_mut(start + offset) {
            *sample += amplitude * (1.0 - offset as f32 / length as f32);
        }
    }
}

/// A chord progression whose chords change once per bar at a fixed tempo.
/// `offbeat_gain` adds accents halfway between beats to mimic an arpeggio or
/// a busy hi-hat; `drift` bends the tempo smoothly from `bpm` by that many
/// BPM over the whole song. Returns the audio and the exact change times.
fn progression_audio(
    bpm: f32,
    chord_beats: usize,
    bars: usize,
    offbeat_gain: f32,
    drift: f32,
) -> (Audio, Vec<f32>) {
    let triads: [[f32; 3]; 4] = [
        [261.63, 329.63, 392.00], // C
        [196.00, 246.94, 293.66], // G
        [220.00, 261.63, 329.63], // Am
        [174.61, 220.00, 261.63], // F
    ];
    let mut beat_times = Vec::new();
    let mut time = 0.0f32;
    let beats = bars * chord_beats;
    for beat in 0..=beats {
        beat_times.push(time);
        // BPM changes linearly with time.
        let progress = time / 40.0;
        let current = bpm + drift * progress.min(1.0);
        let _ = beat;
        time += 60.0 / current;
    }
    let seconds = beat_times[beats] + 1.0;
    let mut samples = vec![0.0f32; (RATE as f32 * seconds) as usize];
    let mut changes = Vec::new();
    for bar in 0..bars {
        let start = beat_times[bar * chord_beats];
        let end = beat_times[(bar + 1) * chord_beats];
        changes.push(start);
        let triad = triads[bar % triads.len()];
        let from = (start * RATE as f32) as usize;
        let to = ((end * RATE as f32) as usize).min(samples.len());
        for i in from..to {
            let t = i as f32 / RATE as f32;
            // Rich, slightly detuned voices keep the chord's loudness steady,
            // like a strummed or keyed instrument rather than three pure tones
            // beating against each other.
            let mut value = 0.0f32;
            for f in triad {
                for (detune, phase) in [(0.9985, 0.0), (1.0, 1.3), (1.0015, 2.1)] {
                    let w = 2.0 * std::f32::consts::PI * f * detune * t + phase;
                    value += (w.sin() + 0.4 * (2.0 * w).sin() + 0.2 * (3.0 * w).sin()) / 3.0;
                }
            }
            samples[i] = value / 9.0 * 0.25;
        }
        for beat in 0..chord_beats {
            let beat_time = beat_times[bar * chord_beats + beat];
            add_click(&mut samples, beat_time, 0.35, 150);
            if offbeat_gain > 0.0 {
                let next = beat_times[bar * chord_beats + beat + 1];
                add_click(&mut samples, (beat_time + next) * 0.5, offbeat_gain, 300);
            }
        }
    }
    (from_pcm(samples, RATE), changes)
}

/// A three-beat waltz bar: one chord per bar, a strong downbeat click and two
/// softer beats. Used to check that the metre detector separates 3/4 from 4/4.
fn waltz_audio(bpm: f32, bars: usize) -> Audio {
    let triads: [[f32; 3]; 4] = [
        [261.63, 329.63, 392.00], // C
        [196.00, 246.94, 293.66], // G
        [220.00, 261.63, 329.63], // Am
        [174.61, 220.00, 261.63], // F
    ];
    let beat = 60.0 / bpm;
    let bar = 3.0 * beat;
    let seconds = bars as f32 * bar + 1.0;
    let mut samples = vec![0.0f32; (RATE as f32 * seconds) as usize];
    for index in 0..bars {
        let start = index as f32 * bar;
        let end = start + bar;
        let triad = triads[index % triads.len()];
        let from = (start * RATE as f32) as usize;
        let to = ((end * RATE as f32) as usize).min(samples.len());
        for i in from..to {
            let t = i as f32 / RATE as f32;
            let mut value = 0.0f32;
            for f in triad {
                for (detune, phase) in [(0.9985, 0.0), (1.0, 1.3), (1.0015, 2.1)] {
                    let w = 2.0 * std::f32::consts::PI * f * detune * t + phase;
                    value += (w.sin() + 0.4 * (2.0 * w).sin() + 0.2 * (3.0 * w).sin()) / 3.0;
                }
            }
            samples[i] = value / 9.0 * 0.25;
        }
        for pulse in 0..3 {
            let at = start + pulse as f32 * beat;
            add_click(&mut samples, at, if pulse == 0 { 0.5 } else { 0.15 }, 150);
        }
    }
    from_pcm(samples, RATE)
}

/// Every chord change must start on the beat it was played on. On the
/// synthetic recording each bar is one chord, so the timing error is simply
/// the distance from each detected change to the true bar line.
fn assert_changes_on_the_beat(audio: &Audio, changes: &[f32], tolerance: f32) {
    let analysis = analyze_with(audio, ChordComplexity::Basic);
    assert!(!analysis.segments.is_empty(), "no chords detected");
    let mut checked = 0;
    let mut worst = 0.0f32;
    for change in changes.iter().skip(1) {
        // Find the detected segment whose start is nearest this true change.
        let nearest = analysis
            .segments
            .iter()
            .map(|segment| (segment.start - change).abs())
            .fold(f32::INFINITY, f32::min);
        if nearest.is_finite() {
            checked += 1;
            worst = worst.max(nearest);
        }
    }
    assert!(checked > 0, "no detected changes");
    assert!(
        worst <= tolerance,
        "worst change error {:.3}s on {:.0} BPM grid (segments: {:?})",
        worst,
        analysis.bpm.unwrap_or(0.0),
        analysis.segments
    );
}

/// Chord changes sit on the beat even when the loudest attacks are the
/// eighth-note off-beats: a strummed arpeggio or a busy hi-hat must not pull
/// the whole chord grid half a beat away from the bar line.
#[test]
fn off_beat_accents_do_not_shift_chord_changes() {
    let (audio, changes) = progression_audio(100.0, 4, 12, 1.0, 0.0);
    let analysis = analyze_with(&audio, ChordComplexity::Basic);
    assert!(
        (analysis.bpm.unwrap_or(0.0) - 100.0).abs() < 0.5,
        "bpm was {:?}",
        analysis.bpm
    );
    assert_eq!(analysis.time_signature.as_deref(), Some("4/4"));
    assert_changes_on_the_beat(&audio, &changes, 0.06);
}

/// A fast waltz is both 3/4 and above the old 150 BPM search ceiling. The
/// detector must report the triple metre and the real beat, not half of it.
#[test]
fn fast_waltz_reports_triple_meter_and_real_beat() {
    let audio = waltz_audio(166.0, 24);
    let analysis = analyze_with(&audio, ChordComplexity::Basic);
    let bpm = analysis.bpm.unwrap_or(0.0);
    assert!((bpm - 166.0).abs() < 3.0, "bpm was {bpm}");
    assert_eq!(
        analysis.time_signature.as_deref(),
        Some("3/4"),
        "meter was {:?}, segments {:?}",
        analysis.time_signature,
        analysis.segments
    );
}

/// A steady studio click needs no correction; the chord changes must land on
/// the exact bar lines across a long progression.
#[test]
fn chord_changes_land_on_the_bar_lines() {
    let (audio, changes) = progression_audio(72.0, 4, 12, 0.0, 0.0);
    assert_changes_on_the_beat(&audio, &changes, 0.06);
}

/// A slow tempo drift (a live band speeding up a little) must not let the
/// chord grid fall a whole beat behind by the end of the song.
#[test]
fn chord_changes_track_a_slow_tempo_drift() {
    let (audio, changes) = progression_audio(90.0, 4, 12, 0.0, 2.0);
    assert_changes_on_the_beat(&audio, &changes, 0.12);
}

/// A tempo that does not land on an onset frame used to round to the nearest
/// frame, stepping 100 BPM down to 99.4. Over a few minutes that slow error
/// pushes the chord grid more than a beat away from the song.
#[test]
fn beat_grid_stays_on_the_click_through_a_long_song() {
    let audio = click_track_at(100.0, 60.0);
    let bpm = tempo::detect_bpm(&audio).expect("tempo should be detected");
    assert!((bpm - 100.0).abs() < 0.05, "bpm was {bpm}");
    let phase = tempo::detect_beat_phase(&audio, bpm).expect("beat phase");
    let period = 60.0 / bpm;
    // The last click before 60 s (beat 99 at 100 BPM) must still sit on the grid.
    let last = 59.4f32;
    let beat = ((last - phase) / period).round();
    let grid_time = phase + beat * period;
    assert!(
        (grid_time - last).abs() < 0.04,
        "grid beat {grid_time:.3}s is off the last click by {:.3}s",
        grid_time - last
    );
}

/// A slow song with busy eighth-note subdivisions: the beat is 70, but the
/// strongest pulse in the onset envelope is twice that.
#[test]
fn subdivided_slow_song_is_not_read_at_double_time() {
    let mut samples = vec![0.0f32; RATE as usize * 20];
    let beat = 60.0 / 70.0;
    for index in 0..((20.0 / (beat / 2.0)) as usize) {
        let time = index as f32 * beat / 2.0;
        let start = (time * RATE as f32) as usize;
        let loud = index % 2 == 0;
        let length = if loud { 400 } else { 90 };
        let height = if loud { 1.0 } else { 0.25 };
        for offset in 0..length {
            if let Some(sample) = samples.get_mut(start + offset) {
                *sample = height * (1.0 - offset as f32 / length as f32);
            }
        }
    }
    let bpm = tempo::detect_bpm(&from_pcm(samples, RATE)).expect("tempo should be detected");
    assert!((65.0..=75.0).contains(&bpm), "bpm was {bpm}");
}

/// A slow pulse with a triplet subdivision: 63 BPM is the beat a listener
/// taps, while a 4:3 dotted reading near 83 BPM can score better because the
/// tempo prior favours faster songs. Raw periodicity must win here.
#[test]
fn triplet_subdivision_does_not_replace_the_slow_pulse() {
    let seconds = 30.0f32;
    let mut samples = vec![0.0f32; (RATE as f32 * seconds) as usize];
    let mut add_clicks = |bpm: f32, amp: f32, length: usize| {
        let mut time = 0.0f32;
        while time < seconds {
            let start = (time * RATE as f32) as usize;
            for offset in 0..length {
                if let Some(sample) = samples.get_mut(start + offset) {
                    *sample += amp * (1.0 - offset as f32 / length as f32);
                }
            }
            time += 60.0 / bpm;
        }
    };
    add_clicks(63.0, 1.0, 500);
    add_clicks(83.35, 0.95, 300);
    for sample in &mut samples {
        *sample = sample.clamp(-1.0, 1.0);
    }
    let bpm = tempo::detect_bpm(&from_pcm(samples, RATE)).expect("tempo should be detected");
    assert!((60.0..=66.0).contains(&bpm), "bpm was {bpm}");
}

/// A 6/8 song at 78 BPM whose sixteenth-note cross-rhythm is louder than the
/// beat: four accents per three beats put the strongest period at 104 BPM
/// (78 x 4/3). Brandon Lake's "Gratitude" measures exactly this way, but the
/// beat a listener taps is the 78.
#[test]
fn dotted_cross_rhythm_does_not_replace_the_6_8_pulse() {
    let seconds = 40.0f32;
    let mut samples = vec![0.0f32; (RATE as f32 * seconds) as usize];
    let mut add_clicks = |bpm: f32, amp: f32, length: usize| {
        let mut time = 0.0f32;
        while time < seconds {
            let start = (time * RATE as f32) as usize;
            for offset in 0..length {
                if let Some(sample) = samples.get_mut(start + offset) {
                    *sample += amp * (1.0 - offset as f32 / length as f32);
                }
            }
            time += 60.0 / bpm;
        }
    };
    add_clicks(78.0, 0.65, 500);
    add_clicks(78.0 * 3.0, 0.18, 160);
    add_clicks(78.0 * 4.0 / 3.0, 1.0, 300);
    for sample in &mut samples {
        *sample = sample.clamp(-1.0, 1.0);
    }
    let bpm = tempo::detect_bpm(&from_pcm(samples, RATE)).expect("tempo should be detected");
    assert!((74.0..=82.0).contains(&bpm), "bpm was {bpm}");
}

#[test]
fn tempo_at_120_bpm() {
    let bpm = tempo::detect_bpm(&click_track()).expect("tempo should be detected");
    assert!((115.0..=125.0).contains(&bpm), "bpm was {bpm}");
}

#[test]
fn beat_phase_aligns_with_clicks() {
    let audio = click_track();
    let bpm = tempo::detect_bpm(&audio).expect("tempo");
    let phase = tempo::detect_beat_phase(&audio, bpm).expect("beat phase");
    let period = 60.0 / bpm;
    let remainder = phase.rem_euclid(period);
    let distance = remainder.min(period - remainder);
    assert!(distance < 0.08, "phase {phase}s, period {period}s");
}

#[test]
fn silent_audio_has_no_beat_phase() {
    let audio = from_pcm(vec![0.0; RATE as usize * 4], RATE);
    assert!(tempo::detect_beat_phase(&audio, 120.0).is_none());
}

#[test]
fn complexity_changes_chord_labels() {
    // C6 has a sixth: the reference app's basic vocabulary keeps the major
    // triad, while the precise vocabulary names the sixth.
    let audio = sine_mix(&[261.63, 329.63, 392.00, 440.00], 3.0);
    let basic = analyze_with(&audio, ChordComplexity::Basic);
    let precise = analyze_with(&audio, ChordComplexity::Precise);
    assert!(!basic.segments.is_empty());
    assert_eq!(basic.complexity, ChordComplexity::Basic);
    assert_eq!(precise.complexity, ChordComplexity::Precise);
    assert!(
        basic
            .segments
            .iter()
            .all(|segment| !segment.chord.contains('6'))
    );
    assert!(precise.segments.iter().any(|segment| segment.chord == "C6"));
}
