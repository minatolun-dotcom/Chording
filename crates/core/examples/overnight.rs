//! Unattended overnight tuning for key, tempo and chord detection.
//!
//! It caches the expensive audio features once, then tries many setting values
//! and scores each one on the whole catalog: key hits, tempo hits, chord
//! coverage, the strict 10-song worship set, and chord-change timing on short
//! synthetic mixes. A deterministic 75/25 song split keeps the search from
//! overfitting the validation group. A winning setting can be written into the
//! defaults in `src/analysis/tuning.rs` when it improves the full catalog.
//!
//! ```text
//! cargo run -p chordai-core --release --example overnight -- --hours 8 --apply
//! ```

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chordai_core::analysis::chroma::{self, Chroma};
use chordai_core::analysis::tempo::{self, TempoFeatures};
use chordai_core::analysis::tuning::{self, Tunables};
use chordai_core::analysis::{ChordComplexity, detect_from_features};
use chordai_core::audio::{Audio, decode, from_pcm};

const CACHE_MAGIC: &[u8; 8] = b"CHFT0002";
const RATE: u32 = 44_100;

#[derive(Clone)]
struct SongMeta {
    file: String,
    title: String,
    key: String,
    bpm: Option<f32>,
    chords: Vec<String>,
    worship: bool,
}

struct Item {
    meta: SongMeta,
    chroma: Chroma,
    tempo: TempoFeatures,
}

struct Synthetic {
    chroma: Chroma,
    tempo: TempoFeatures,
    bpm: f32,
    truth: Vec<String>,
}

#[derive(Clone, Copy, Default)]
struct Metrics {
    songs: usize,
    key_hits: usize,
    tempo_checked: usize,
    tempo_hits: usize,
    coverage_sum: f32,
    worship_songs: usize,
    worship_passed: usize,
}

impl Metrics {
    fn add(&mut self, other: &Metrics) {
        self.songs += other.songs;
        self.key_hits += other.key_hits;
        self.tempo_checked += other.tempo_checked;
        self.tempo_hits += other.tempo_hits;
        self.coverage_sum += other.coverage_sum;
        self.worship_songs += other.worship_songs;
        self.worship_passed += other.worship_passed;
    }

    fn key_rate(&self) -> f32 {
        rate(self.key_hits, self.songs)
    }

    fn tempo_rate(&self) -> f32 {
        rate(self.tempo_hits, self.tempo_checked)
    }

    fn coverage(&self) -> f32 {
        rate_f32(self.coverage_sum, self.songs)
    }

    fn worship_rate(&self) -> f32 {
        rate(self.worship_passed, self.worship_songs)
    }
}

fn rate(hits: usize, total: usize) -> f32 {
    if total == 0 {
        0.0
    } else {
        hits as f32 / total as f32
    }
}

fn rate_f32(sum: f32, total: usize) -> f32 {
    if total == 0 { 0.0 } else { sum / total as f32 }
}

/// Overall score: key, chord coverage, tempo, strict worship and chord timing.
fn overall(metrics: &Metrics, timing: f32) -> f32 {
    0.30 * metrics.key_rate()
        + 0.25 * metrics.coverage()
        + 0.15 * metrics.tempo_rate()
        + 0.10 * metrics.worship_rate()
        + 0.20 * timing
}

fn parse_songs(text: &str, worship: bool) -> Vec<SongMeta> {
    let mut songs = Vec::new();
    let mut current: Option<SongMeta> = None;
    let mut in_chords = false;
    for line in text.lines() {
        let t = line.trim();
        if t == "Song {" {
            current = Some(SongMeta {
                file: String::new(),
                title: String::new(),
                key: String::new(),
                bpm: None,
                chords: Vec::new(),
                worship,
            });
            in_chords = false;
            continue;
        }
        let Some(song) = current.as_mut() else {
            continue;
        };
        if t == "}," || t == "}" {
            if !song.file.is_empty() {
                songs.push(current.take().unwrap());
            } else {
                current = None;
            }
            in_chords = false;
            continue;
        }
        if in_chords {
            extract_quoted(t, &mut song.chords);
            if t.contains(']') {
                in_chords = false;
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("file:") {
            song.file = first_quoted(rest).unwrap_or_default();
        } else if let Some(rest) = t.strip_prefix("title:") {
            song.title = first_quoted(rest).unwrap_or_default();
        } else if let Some(rest) = t.strip_prefix("key:") {
            song.key = first_quoted(rest).unwrap_or_default();
        } else if let Some(rest) = t.strip_prefix("bpm:") {
            let rest = rest.trim();
            if let Some(start) = rest.find("Some(") {
                if let Some(end) = rest[start + 5..].find(')') {
                    song.bpm = rest[start + 5..start + 5 + end].trim().parse().ok();
                }
            }
        } else if let Some(rest) = t.strip_prefix("chords:") {
            extract_quoted(rest, &mut song.chords);
            if !rest.contains(']') {
                in_chords = true;
            }
        }
    }
    songs
}

fn first_quoted(text: &str) -> Option<String> {
    let start = text.find('"')? + 1;
    let end = text[start..].find('"')? + start;
    Some(text[start..end].to_string())
}

fn extract_quoted(text: &str, out: &mut Vec<String>) {
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else {
            break;
        };
        out.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
}

fn load_catalog(manifest: &Path) -> Result<Vec<SongMeta>, String> {
    let genres_path = manifest.join("tests/genres.rs");
    let worship_path = manifest.join("tests/real_world.rs");
    let genres_text =
        fs::read_to_string(&genres_path).map_err(|e| format!("{genres_path:?}: {e}"))?;
    let worship_text =
        fs::read_to_string(&worship_path).map_err(|e| format!("{worship_path:?}: {e}"))?;
    let mut songs = parse_songs(&genres_text, false);
    let worship = parse_songs(&worship_text, true);
    if songs.is_empty() || worship.is_empty() {
        return Err(format!(
            "catalog parse found {} genre and {} worship songs",
            songs.len(),
            worship.len()
        ));
    }
    songs.extend(worship);
    songs.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(songs)
}

fn cache_path(cache_dir: &Path, file: &str) -> PathBuf {
    cache_dir.join(format!("{file}.feat"))
}

fn write_floats<W: Write>(out: &mut W, values: &[f32]) -> io::Result<()> {
    out.write_all(&(values.len() as u32).to_le_bytes())?;
    for value in values {
        out.write_all(&value.to_le_bytes())?;
    }
    Ok(())
}

fn write_frames<W: Write>(out: &mut W, frames: &[[f32; 12]]) -> io::Result<()> {
    out.write_all(&(frames.len() as u32).to_le_bytes())?;
    for frame in frames {
        for value in frame {
            out.write_all(&value.to_le_bytes())?;
        }
    }
    Ok(())
}

fn save_features(path: &Path, chroma: &Chroma, tempo: &TempoFeatures) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut out = BufWriter::new(File::create(&tmp)?);
    out.write_all(CACHE_MAGIC)?;
    out.write_all(&chroma.hop_seconds.to_le_bytes())?;
    out.write_all(&chroma.center_offset.to_le_bytes())?;
    write_frames(&mut out, &chroma.frames)?;
    write_frames(&mut out, &chroma.side)?;
    write_frames(&mut out, &chroma.bass)?;
    write_floats(&mut out, &tempo.onset_coarse)?;
    write_floats(&mut out, &tempo.onset_fine)?;
    out.write_all(&tempo.frame_rate.to_le_bytes())?;
    out.flush()?;
    drop(out);
    fs::rename(tmp, path)
}

fn read_floats<R: Read>(input: &mut R) -> io::Result<Vec<f32>> {
    let mut buf = [0u8; 4];
    input.read_exact(&mut buf)?;
    let len = u32::from_le_bytes(buf) as usize;
    if len > 10_000_000 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad float count",
        ));
    }
    let mut values = Vec::with_capacity(len);
    for _ in 0..len {
        input.read_exact(&mut buf)?;
        values.push(f32::from_le_bytes(buf));
    }
    Ok(values)
}

fn read_frames<R: Read>(input: &mut R) -> io::Result<Vec<[f32; 12]>> {
    let mut buf = [0u8; 4];
    input.read_exact(&mut buf)?;
    let len = u32::from_le_bytes(buf) as usize;
    if len > 1_000_000 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad frame count",
        ));
    }
    let mut frames = Vec::with_capacity(len);
    for _ in 0..len {
        let mut frame = [0.0f32; 12];
        for value in &mut frame {
            input.read_exact(&mut buf)?;
            *value = f32::from_le_bytes(buf);
        }
        frames.push(frame);
    }
    Ok(frames)
}

fn load_features(path: &Path) -> io::Result<(Chroma, TempoFeatures)> {
    let mut input = BufReader::new(File::open(path)?);
    let mut magic = [0u8; 8];
    input.read_exact(&mut magic)?;
    if &magic != CACHE_MAGIC {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "cache version"));
    }
    let mut word = [0u8; 4];
    input.read_exact(&mut word)?;
    let hop_seconds = f32::from_le_bytes(word);
    input.read_exact(&mut word)?;
    let center_offset = f32::from_le_bytes(word);
    let frames = read_frames(&mut input)?;
    let side = read_frames(&mut input)?;
    let bass = read_frames(&mut input)?;
    let onset_coarse = read_floats(&mut input)?;
    let onset_fine = read_floats(&mut input)?;
    input.read_exact(&mut word)?;
    let frame_rate = f32::from_le_bytes(word);
    Ok((
        Chroma {
            frames,
            side,
            bass,
            hop_seconds,
            center_offset,
        },
        TempoFeatures {
            onset_coarse,
            onset_fine,
            frame_rate,
        },
    ))
}

fn load_items(
    songs: &[SongMeta],
    audio_dir: &Path,
    cache_dir: &Path,
    refresh_cache: bool,
) -> Result<Vec<Item>, String> {
    fs::create_dir_all(cache_dir).map_err(|e| format!("{cache_dir:?}: {e}"))?;
    let mut items = Vec::with_capacity(songs.len());
    let mut built = 0usize;
    for (index, meta) in songs.iter().enumerate() {
        let path = cache_path(cache_dir, &meta.file);
        let cached = if refresh_cache {
            None
        } else {
            load_features(&path).ok()
        };
        let (chroma, tempo) = match cached {
            Some(features) => features,
            None => {
                let audio_path = audio_dir.join(&meta.file);
                let audio = decode(&audio_path)
                    .map_err(|e| format!("could not decode {}: {e}", audio_path.display()))?;
                let chroma = chroma::compute(&audio);
                let tempo = tempo::features(&audio)
                    .ok_or_else(|| format!("no tempo features for {}", meta.file))?;
                save_features(&path, &chroma, &tempo)
                    .map_err(|e| format!("could not cache {path:?}: {e}"))?;
                built += 1;
                if built == 1 || built % 10 == 0 {
                    println!(
                        "  cached features for {built} new recording(s) ({} / {})",
                        index + 1,
                        songs.len()
                    );
                }
                (chroma, tempo)
            }
        };
        items.push(Item {
            meta: meta.clone(),
            chroma,
            tempo,
        });
    }
    if built > 0 {
        println!("  feature cache: {} new, {} total", built, items.len());
    }
    Ok(items)
}

fn tempo_matches(detected: f32, reference: f32) -> bool {
    let ratio = detected / reference;
    [1.0, 2.0, 0.5]
        .iter()
        .any(|target| (ratio / target - 1.0).abs() <= 0.035)
}

fn evaluate_one(item: &Item) -> Metrics {
    let tune = tuning::current();
    let bpm = tempo::detect_bpm_from_features(&item.tempo, &tune);
    let beat_phase =
        bpm.and_then(|value| tempo::detect_beat_phase_from_features(&item.tempo, value));
    let (key, _, segments) =
        detect_from_features(&item.chroma, bpm, beat_phase, ChordComplexity::Basic);
    let key_ok = key.as_deref() == Some(item.meta.key.as_str());
    let tempo_checked = item.meta.bpm.is_some();
    let tempo_ok = item
        .meta
        .bpm
        .is_none_or(|reference| bpm.is_some_and(|value| tempo_matches(value, reference)));
    let mut covered = 0.0f32;
    let mut total = 0.0f32;
    for segment in &segments {
        let seconds = (segment.end - segment.start).max(0.0);
        total += seconds;
        if item.meta.chords.iter().any(|name| name == &segment.chord) {
            covered += seconds;
        }
    }
    let share = if total > 0.0 { covered / total } else { 0.0 };
    let mut metrics = Metrics {
        songs: 1,
        key_hits: usize::from(key_ok),
        tempo_checked: usize::from(tempo_checked),
        tempo_hits: usize::from(tempo_checked && tempo_ok),
        coverage_sum: share,
        worship_songs: usize::from(item.meta.worship),
        worship_passed: usize::from(item.meta.worship && key_ok && tempo_ok && share >= 0.85),
    };
    metrics.songs = 1;
    metrics
}

fn evaluate_real(items: &[Item], indices: &[usize], threads: usize) -> Metrics {
    if threads <= 1 || indices.len() < 8 {
        let mut total = Metrics::default();
        for &index in indices {
            total.add(&evaluate_one(&items[index]));
        }
        return total;
    }
    let chunk = indices.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let handles: Vec<_> = indices
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    let mut total = Metrics::default();
                    for &index in part {
                        total.add(&evaluate_one(&items[index]));
                    }
                    total
                })
            })
            .collect();
        let mut total = Metrics::default();
        for handle in handles {
            total.add(&handle.join().unwrap());
        }
        total
    })
}

// --- Synthetic mixes for chord-change timing ---

fn midi(name: &str) -> f32 {
    let mut chars = name.chars();
    let letter = chars.next().expect("note name");
    let mut semitone = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        other => panic!("unknown note {other}"),
    };
    let mut octave = 4;
    for ch in chars {
        match ch {
            '#' => semitone += 1,
            'b' => semitone -= 1,
            digit => octave = digit.to_digit(10).expect("octave"),
        }
    }
    (octave * 12 + semitone) as f32
}

fn frequency(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

fn root_of(chord: &str) -> f32 {
    let mut cut = chord.chars().next().map_or(0, |ch| ch.len_utf8());
    if matches!(chord.chars().nth(1), Some('#' | 'b')) {
        cut += 1;
    }
    midi(&chord[..cut])
}

fn intervals_of(chord: &str) -> [f32; 3] {
    if chord.ends_with('m') {
        [0.0, 3.0, 7.0]
    } else {
        [0.0, 4.0, 7.0]
    }
}

fn render_mix(progression: &[(&str, u32)], bpm: f32) -> Audio {
    let beat = 60.0 / bpm;
    let total_beats: u32 = progression.iter().map(|(_, beats)| *beats).sum();
    let seconds = total_beats as f32 * beat + 0.5;
    let count = (RATE as f32 * seconds) as usize;
    let mut samples = vec![0.0f32; count];
    let mut beats: Vec<&str> = Vec::new();
    for (chord, length) in progression {
        beats.extend(std::iter::repeat_n(*chord, *length as usize));
    }
    for (index, sample) in samples.iter_mut().enumerate() {
        let time = index as f32 / RATE as f32;
        let beat_index = (time / beat) as usize;
        let Some(&chord) = beats.get(beat_index) else {
            continue;
        };
        let in_beat = time - beat_index as f32 * beat;
        let root = root_of(chord);
        let mut value = 0.0;
        for (tone_index, interval) in intervals_of(chord).iter().enumerate() {
            let local = (in_beat - tone_index as f32 * 0.012).max(0.0);
            let envelope = (0.35 * (-5.0 * local).exp()).max(0.0);
            value += envelope
                * (2.0 * std::f32::consts::PI * frequency(root + 12.0 + *interval) * time).sin();
        }
        value += 0.45
            * (-4.0 * in_beat).exp()
            * (2.0 * std::f32::consts::PI * frequency(root - 12.0) * time).sin();
        value +=
            0.20 * (-50.0 * in_beat).exp() * (2.0 * std::f32::consts::PI * 1300.0 * time).sin();
        *sample = value;
    }
    let peak = samples
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    if peak > 0.0 {
        let gain = 0.82 / peak;
        for sample in &mut samples {
            *sample *= gain;
        }
    }
    from_pcm(samples, RATE)
}

fn synthetic_cases() -> Vec<Synthetic> {
    let cases: [(Vec<(&str, u32)>, f32); 3] = [
        (
            vec![
                ("C", 4),
                ("G", 4),
                ("Am", 4),
                ("F", 4),
                ("C", 4),
                ("G", 4),
                ("Am", 4),
                ("F", 4),
            ],
            100.0,
        ),
        (
            vec![
                ("G", 4),
                ("D", 4),
                ("Em", 4),
                ("C", 4),
                ("G", 4),
                ("D", 4),
                ("Em", 4),
                ("C", 4),
            ],
            78.0,
        ),
        (
            vec![
                ("C", 4),
                ("G", 2),
                ("D", 2),
                ("Am", 4),
                ("F", 4),
                ("C", 4),
                ("G", 2),
                ("D", 2),
                ("Am", 4),
                ("F", 4),
            ],
            112.0,
        ),
    ];
    cases
        .into_iter()
        .map(|(progression, bpm)| {
            let mut truth = Vec::new();
            for (chord, length) in &progression {
                truth.extend(std::iter::repeat_n(chord.to_string(), *length as usize));
            }
            let audio = render_mix(&progression, bpm);
            let chroma = chroma::compute(&audio);
            let tempo = tempo::features(&audio).expect("synthetic tempo features");
            Synthetic {
                chroma,
                tempo,
                bpm,
                truth,
            }
        })
        .collect()
}

fn synthetic_accuracy(cases: &[Synthetic]) -> f32 {
    let tune = tuning::current();
    let mut hit = 0usize;
    let mut total = 0usize;
    for case in cases {
        let detected_bpm = tempo::detect_bpm_from_features(&case.tempo, &tune);
        let beat_phase = detected_bpm
            .and_then(|value| tempo::detect_beat_phase_from_features(&case.tempo, value));
        let (_, _, segments) = detect_from_features(
            &case.chroma,
            detected_bpm,
            beat_phase,
            ChordComplexity::Basic,
        );
        let beat = 60.0 / case.bpm;
        for (index, want) in case.truth.iter().enumerate() {
            for step in 0..4 {
                let time = (index as f32 + (step as f32 + 0.5) / 4.0) * beat;
                total += 1;
                let got = segments
                    .iter()
                    .find(|segment| time >= segment.start && time < segment.end)
                    .map(|segment| segment.chord.as_str());
                if got == Some(want.as_str()) {
                    hit += 1;
                }
            }
        }
    }
    rate(hit, total)
}

// --- Tunable parameter table ---

const PARAMS: [(&str, f32, f32); 37] = [
    ("coverage_ratio", 0.05, 0.45),
    ("simplicity_margin", 0.0, 0.30),
    ("confidence_threshold", 0.10, 0.90),
    ("foreign_chord_penalty", 0.0, 0.50),
    ("quality_mismatch_penalty", 0.0, 0.50),
    ("mediant_penalty", 0.0, 0.50),
    ("bass_root_bonus", 0.0, 0.40),
    ("dominant_major_bonus", 0.0, 0.30),
    ("relative_major_bass_ratio", 1.0, 3.0),
    ("relative_major_bass_floor", 0.0, 0.80),
    ("switch_cost", 0.05, 1.0),
    ("change_cost_beat2", 0.10, 1.8),
    ("change_cost_beat3", 0.0, 0.80),
    ("change_cost_beat4", 0.10, 1.8),
    ("key_hint_threshold", 0.20, 0.90),
    ("chroma_sure_confidence", 0.80, 0.999),
    ("opening_minor_confidence", 0.55, 0.94),
    ("minor_degrees_confidence", 0.70, 0.999),
    ("opening_minor_share", 0.05, 0.50),
    ("opening_quality_max_ratio", 1.0, 2.0),
    ("low_band_quality_max_ratio", 1.0, 2.0),
    ("low_band_minor_ratio", 1.0, 1.5),
    ("minor_degrees_chord_share", 0.10, 0.80),
    ("minor_share_low", 0.10, 0.55),
    ("minor_share_high", 0.45, 0.90),
    ("relative_minor_share", 0.02, 0.35),
    ("relative_minor_tail_share", 0.05, 0.50),
    ("ending_min_share", 0.05, 0.35),
    ("ending_margin", 1.0, 3.0),
    ("preferred_bpm", 70.0, 130.0),
    ("prior_sigma", 0.30, 1.5),
    ("half_time_above_bpm", 110.0, 150.0),
    ("half_time_ratio", 0.30, 1.0),
    ("slower_peak_ratio", 0.60, 0.98),
    ("slower_peak_strength", 0.50, 1.0),
    ("fast_peak_strength", 0.40, 1.0),
    ("cross_rhythm_peak_strength", 0.40, 1.0),
];

fn get_param(tune: &Tunables, index: usize) -> f32 {
    match index {
        0 => tune.coverage_ratio,
        1 => tune.simplicity_margin,
        2 => tune.confidence_threshold,
        3 => tune.foreign_chord_penalty,
        4 => tune.quality_mismatch_penalty,
        5 => tune.mediant_penalty,
        6 => tune.bass_root_bonus,
        7 => tune.dominant_major_bonus,
        8 => tune.relative_major_bass_ratio,
        9 => tune.relative_major_bass_floor,
        10 => tune.switch_cost,
        11 => tune.change_cost[1],
        12 => tune.change_cost[2],
        13 => tune.change_cost[3],
        14 => tune.key_hint_threshold,
        15 => tune.chroma_sure_confidence,
        16 => tune.opening_minor_confidence,
        17 => tune.minor_degrees_confidence,
        18 => tune.opening_minor_share,
        19 => tune.opening_quality_max_ratio,
        20 => tune.low_band_quality_max_ratio,
        21 => tune.low_band_minor_ratio,
        22 => tune.minor_degrees_chord_share,
        23 => tune.minor_share_low,
        24 => tune.minor_share_high,
        25 => tune.relative_minor_share,
        26 => tune.relative_minor_tail_share,
        27 => tune.ending_min_share,
        28 => tune.ending_margin,
        29 => tune.preferred_bpm,
        30 => tune.prior_sigma,
        31 => tune.half_time_above_bpm,
        32 => tune.half_time_ratio,
        33 => tune.slower_peak_ratio,
        34 => tune.slower_peak_strength,
        35 => tune.fast_peak_strength,
        36 => tune.cross_rhythm_peak_strength,
        _ => 0.0,
    }
}

fn set_param(tune: &mut Tunables, index: usize, value: f32) {
    match index {
        0 => tune.coverage_ratio = value,
        1 => tune.simplicity_margin = value,
        2 => tune.confidence_threshold = value,
        3 => tune.foreign_chord_penalty = value,
        4 => tune.quality_mismatch_penalty = value,
        5 => tune.mediant_penalty = value,
        6 => tune.bass_root_bonus = value,
        7 => tune.dominant_major_bonus = value,
        8 => tune.relative_major_bass_ratio = value,
        9 => tune.relative_major_bass_floor = value,
        10 => tune.switch_cost = value,
        11 => tune.change_cost[1] = value,
        12 => tune.change_cost[2] = value,
        13 => tune.change_cost[3] = value,
        14 => tune.key_hint_threshold = value,
        15 => tune.chroma_sure_confidence = value,
        16 => tune.opening_minor_confidence = value,
        17 => tune.minor_degrees_confidence = value,
        18 => tune.opening_minor_share = value,
        19 => tune.opening_quality_max_ratio = value,
        20 => tune.low_band_quality_max_ratio = value,
        21 => tune.low_band_minor_ratio = value,
        22 => tune.minor_degrees_chord_share = value,
        23 => tune.minor_share_low = value,
        24 => tune.minor_share_high = value,
        25 => tune.relative_minor_share = value,
        26 => tune.relative_minor_tail_share = value,
        27 => tune.ending_min_share = value,
        28 => tune.ending_margin = value,
        29 => tune.preferred_bpm = value,
        30 => tune.prior_sigma = value,
        31 => tune.half_time_above_bpm = value,
        32 => tune.half_time_ratio = value,
        33 => tune.slower_peak_ratio = value,
        34 => tune.slower_peak_strength = value,
        35 => tune.fast_peak_strength = value,
        36 => tune.cross_rhythm_peak_strength = value,
        _ => {}
    }
}

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn normal(&mut self) -> f32 {
        let u1 = self.unit().max(1e-6);
        let u2 = self.unit();
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f32::consts::PI * u2).cos()
    }
}

fn format_metrics(metrics: &Metrics, timing: f32) -> String {
    format!(
        "overall {:.4} | key {}/{} ({:.1}%) | coverage {:.1}% | tempo {}/{} ({:.1}%) | worship {}/{} | timing {:.1}%",
        overall(metrics, timing),
        metrics.key_hits,
        metrics.songs,
        metrics.key_rate() * 100.0,
        metrics.coverage() * 100.0,
        metrics.tempo_hits,
        metrics.tempo_checked,
        metrics.tempo_rate() * 100.0,
        metrics.worship_passed,
        metrics.worship_songs,
        timing * 100.0
    )
}

fn render_defaults(tune: &Tunables) -> String {
    format!(
        "impl Default for Tunables {{\n    fn default() -> Self {{\n        Self {{\n            coverage_ratio: {0:?},\n            simplicity_margin: {1:?},\n            confidence_threshold: {2:?},\n            foreign_chord_penalty: {3:?},\n            quality_mismatch_penalty: {4:?},\n            mediant_penalty: {5:?},\n            bass_root_bonus: {6:?},\n            dominant_major_bonus: {7:?},\n            relative_major_bass_ratio: {8:?},\n            relative_major_bass_floor: {9:?},\n            switch_cost: {10:?},\n            change_cost: [{11:?}, {12:?}, {13:?}, {14:?}],\n            key_hint_threshold: {15:?},\n            chroma_sure_confidence: {16:?},\n            opening_minor_confidence: {17:?},\n            minor_degrees_confidence: {18:?},\n            opening_minor_share: {19:?},\n            opening_quality_max_ratio: {20:?},\n            low_band_quality_max_ratio: {21:?},\n            low_band_minor_ratio: {22:?},\n            minor_degrees_chord_share: {23:?},\n            minor_share_low: {24:?},\n            minor_share_high: {25:?},\n            relative_minor_share: {26:?},\n            relative_minor_tail_share: {27:?},\n            ending_min_share: {28:?},\n            ending_margin: {29:?},\n            preferred_bpm: {30:?},\n            prior_sigma: {31:?},\n            half_time_above_bpm: {32:?},\n            half_time_ratio: {33:?},\n            slower_peak_ratio: {34:?},\n            slower_peak_strength: {35:?},\n            fast_peak_strength: {36:?},\n            cross_rhythm_peak_strength: {37:?},\n        }}\n    }}\n}}",
        tune.coverage_ratio,
        tune.simplicity_margin,
        tune.confidence_threshold,
        tune.foreign_chord_penalty,
        tune.quality_mismatch_penalty,
        tune.mediant_penalty,
        tune.bass_root_bonus,
        tune.dominant_major_bonus,
        tune.relative_major_bass_ratio,
        tune.relative_major_bass_floor,
        tune.switch_cost,
        tune.change_cost[0],
        tune.change_cost[1],
        tune.change_cost[2],
        tune.change_cost[3],
        tune.key_hint_threshold,
        tune.chroma_sure_confidence,
        tune.opening_minor_confidence,
        tune.minor_degrees_confidence,
        tune.opening_minor_share,
        tune.opening_quality_max_ratio,
        tune.low_band_quality_max_ratio,
        tune.low_band_minor_ratio,
        tune.minor_degrees_chord_share,
        tune.minor_share_low,
        tune.minor_share_high,
        tune.relative_minor_share,
        tune.relative_minor_tail_share,
        tune.ending_min_share,
        tune.ending_margin,
        tune.preferred_bpm,
        tune.prior_sigma,
        tune.half_time_above_bpm,
        tune.half_time_ratio,
        tune.slower_peak_ratio,
        tune.slower_peak_strength,
        tune.fast_peak_strength,
        tune.cross_rhythm_peak_strength,
    )
}

fn apply_defaults(manifest: &Path, tune: &Tunables) -> Result<String, String> {
    let path = manifest.join("src/analysis/tuning.rs");
    let original = fs::read_to_string(&path).map_err(|e| format!("{path:?}: {e}"))?;
    let start = original
        .find("impl Default for Tunables {")
        .ok_or_else(|| "default block not found".to_string())?;
    let end = original[start..]
        .find("\n}\n\nstatic CURRENT")
        .map(|offset| start + offset + 2)
        .ok_or_else(|| "end of default block not found".to_string())?;
    let mut updated = String::with_capacity(original.len());
    updated.push_str(&original[..start]);
    updated.push_str(&render_defaults(tune));
    updated.push_str(&original[end..]);
    if updated == original {
        return Ok("defaults already match the best tuning".to_string());
    }
    fs::write(&path, &updated).map_err(|e| format!("{path:?}: {e}"))?;
    let status = std::process::Command::new("cargo")
        .args(["test", "-p", "chordai-core", "--release", "--lib"])
        .current_dir(
            manifest
                .parent()
                .and_then(|p| p.parent())
                .unwrap_or(manifest),
        )
        .status()
        .map_err(|e| format!("could not run tests: {e}"))?;
    if !status.success() {
        fs::write(&path, &original).map_err(|e| format!("restore {path:?}: {e}"))?;
        return Err("core unit tests failed; defaults were restored".to_string());
    }
    Ok(format!("applied to {}", path.display()))
}

fn parse_args() -> Result<(Duration, Option<usize>, bool, bool, bool, u64), String> {
    let mut hours = 8.0f64;
    let mut seconds: Option<f64> = None;
    let mut max_candidates = None;
    let mut refresh_cache = false;
    let mut apply = false;
    let mut fresh = false;
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--hours" => {
                hours = args
                    .next()
                    .ok_or("--hours needs a number")?
                    .parse()
                    .map_err(|_| "--hours needs a number")?;
            }
            "--seconds" => {
                seconds = Some(
                    args.next()
                        .ok_or("--seconds needs a number")?
                        .parse()
                        .map_err(|_| "--seconds needs a number")?,
                );
            }
            "--max-candidates" => {
                max_candidates = Some(
                    args.next()
                        .ok_or("--max-candidates needs a number")?
                        .parse()
                        .map_err(|_| "--max-candidates needs a number")?,
                );
            }
            "--refresh-cache" => refresh_cache = true,
            "--apply" => apply = true,
            "--fresh" => fresh = true,
            "--seed" => {
                seed = args
                    .next()
                    .ok_or("--seed needs a number")?
                    .parse()
                    .map_err(|_| "--seed needs a number")?;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let duration = Duration::from_secs_f64(seconds.unwrap_or(hours * 3600.0));
    Ok((duration, max_candidates, refresh_cache, apply, fresh, seed))
}

fn main() -> Result<(), String> {
    let (duration, max_candidates, refresh_cache, apply, fresh, seed) = parse_args()?;
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.join("../..");
    let audio_dir = std::env::var_os("CHORDAI_REAL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("tests/data/real"));
    let cache_dir = root.join("target/overnight-cache/v1");
    let out_dir = root.join("target/overnight");
    fs::create_dir_all(&out_dir).map_err(|e| format!("{out_dir:?}: {e}"))?;
    let best_path = out_dir.join("best.json");
    let report_path = out_dir.join("report.md");
    let log_path = out_dir.join("log.txt");

    println!("Loading song catalog...");
    let songs = load_catalog(&manifest)?;
    println!(
        "  {} recordings ({} worship)",
        songs.len(),
        songs.iter().filter(|song| song.worship).count()
    );
    println!("Loading or building cached audio features...");
    let items = load_items(&songs, &audio_dir, &cache_dir, refresh_cache)?;
    let synthetic = synthetic_cases();
    let threads = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .min(4);

    // Split sorted songs every fourth track to validation. This spreads the
    // worship tracks and the verified-tempo tracks across both groups.
    let mut train = Vec::new();
    let mut validation = Vec::new();
    for index in 0..items.len() {
        if index % 4 == 3 {
            validation.push(index);
        } else {
            train.push(index);
        }
    }
    println!(
        "  train {} songs, validation {} songs, {} threads",
        train.len(),
        validation.len(),
        threads
    );

    let defaults = Tunables::default();
    tuning::set(defaults);
    let default_train = evaluate_real(&items, &train, threads);
    let default_timing = synthetic_accuracy(&synthetic);
    let default_val = evaluate_real(&items, &validation, threads);
    let default_val_score = overall(&default_val, default_timing);
    print!("Baseline train: ");
    println!("{}", format_metrics(&default_train, default_timing));
    print!("Baseline validation: ");
    println!("{}", format_metrics(&default_val, default_timing));

    let loaded = if fresh {
        None
    } else {
        fs::read_to_string(&best_path)
            .ok()
            .and_then(|text| serde_json::from_str::<Tunables>(&text).ok())
    };
    let mut current = loaded.unwrap_or(defaults);
    tuning::set(current);
    let mut best_train = evaluate_real(&items, &train, threads);
    let mut best_timing = synthetic_accuracy(&synthetic);
    let mut best_train_score = overall(&best_train, best_timing);
    let mut best_val = evaluate_real(&items, &validation, threads);
    let mut best_val_score = overall(&best_val, best_timing);
    let mut best_val_seen = best_val_score.max(default_val_score);
    if loaded.is_none() {
        println!("Starting from default settings.");
    } else {
        print!("Resumed best train: ");
        println!("{}", format_metrics(&best_train, best_timing));
    }

    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| format!("{log_path:?}: {e}"))?;
    writeln!(
        log,
        "start seed={seed:016x} train={} val={}",
        train.len(),
        validation.len()
    )
    .ok();

    let start = Instant::now();
    let deadline = start + duration;
    let mut rng = Rng(seed | 1);
    let mut iterations = 0usize;
    let mut accepted = 0usize;
    let mut step = 0.15f32;
    let mut stale = 0usize;
    println!(
        "Searching for {} ... results in {}",
        humantime(duration),
        out_dir.display()
    );

    while Instant::now() < deadline && max_candidates.is_none_or(|limit| iterations < limit) {
        iterations += 1;
        let mut candidate = current;
        let changes = 1 + usize::from(rng.unit() < 0.15);
        let mut touched = Vec::new();
        for _ in 0..changes {
            let param = (rng.next_u64() % PARAMS.len() as u64) as usize;
            let (_, low, high) = PARAMS[param];
            let old = get_param(&candidate, param);
            let value = (old + rng.normal() * (high - low) * step).clamp(low, high);
            set_param(&mut candidate, param, value);
            touched.push(param);
        }
        tuning::set(candidate);
        let train_metrics = evaluate_real(&items, &train, threads);
        let timing = synthetic_accuracy(&synthetic);
        let train_score = overall(&train_metrics, timing);
        let mut accepted_now = false;
        if train_score > best_train_score + 1e-7 {
            let val_metrics = evaluate_real(&items, &validation, threads);
            let val_score = overall(&val_metrics, timing);
            if val_score >= best_val_seen - 0.001 {
                best_train = train_metrics;
                best_train_score = train_score;
                best_val = val_metrics;
                best_val_score = val_score;
                best_val_seen = best_val_seen.max(val_score);
                best_timing = timing;
                current = candidate;
                accepted += 1;
                accepted_now = true;
                stale = 0;
                let mut changed = String::new();
                for param in touched {
                    changed.push_str(&format!(
                        " {}={:.4}",
                        PARAMS[param].0,
                        get_param(&candidate, param)
                    ));
                }
                let line = format!(
                    "[{:>6.1}s] #{} accepted #{acc}: {} changed:{changed}",
                    start.elapsed().as_secs_f32(),
                    iterations,
                    format_metrics(&best_train, timing),
                    acc = accepted
                );
                println!("{line}");
                writeln!(log, "{line}").ok();
                log.flush().ok();
                let json = serde_json::to_string_pretty(&current)
                    .map_err(|e| format!("could not save best tuning: {e}"))?;
                fs::write(&best_path, json).map_err(|e| format!("{best_path:?}: {e}"))?;
            } else {
                stale += 1;
                writeln!(
                    log,
                    "rejected overfit #{} train {:.4} val {:.4} (floor {:.4})",
                    iterations,
                    train_score,
                    val_score,
                    best_val_seen - 0.001
                )
                .ok();
            }
        } else {
            stale += 1;
        }
        if !accepted_now && stale > 0 && stale % 30 == 0 {
            step *= 0.65;
            if step < 0.008 {
                step = 0.15;
            }
            println!(
                "[{:>6.1}s] #{} accepted={accepted} best_train={:.4} step={:.3}",
                start.elapsed().as_secs_f32(),
                iterations,
                best_train_score,
                step
            );
            writeln!(
                log,
                "progress #{} accepted={accepted} best_train={:.4} best_val={:.4} step={:.3}",
                iterations, best_train_score, best_val_score, step
            )
            .ok();
            log.flush().ok();
        }
        if iterations % 20 == 0 {
            log.flush().ok();
        }
    }

    // Save the best result, report both groups, and optionally apply it.
    let mut baseline_all = default_train;
    baseline_all.add(&default_val);
    let mut best_all = best_train;
    best_all.add(&best_val);
    let baseline_score = overall(&baseline_all, default_timing);
    let best_score = overall(&best_all, best_timing);
    let improved =
        best_score > baseline_score + 1e-5 && best_val_score >= default_val_score - 0.001;
    let json = serde_json::to_string_pretty(&current).map_err(|e| format!("json: {e}"))?;
    fs::write(&best_path, &json).map_err(|e| format!("{best_path:?}: {e}"))?;

    let mut changed = Vec::new();
    for (index, (name, _, _)) in PARAMS.iter().enumerate() {
        let old = get_param(&defaults, index);
        let new = get_param(&current, index);
        if (old - new).abs() > 1e-6 {
            changed.push(format!("- `{name}`: {old:.4} -> {new:.4}"));
        }
    }
    let change_cost_old = defaults.change_cost[0];
    if (change_cost_old - current.change_cost[0]).abs() > 1e-6 {
        changed.push(format!(
            "- `change_cost[0]`: {:.4} -> {:.4}",
            defaults.change_cost[0], current.change_cost[0]
        ));
    }

    let report = format!(
        "# Overnight tuning report\n\n\
         - Time: {:.1} minutes\n\
         - Candidates tested: {iterations}\n\
         - Accepted changes: {accepted}\n\
         - Baseline overall: {:.4}\n\
         - Best overall: {:.4}\n\
         - Improved on the full catalog and validation: {}\n\n\
         ## Baseline (all {} songs)\n\n{}\n\n\
         ## Best (all {} songs)\n\n{}\n\n\
         ## Validation group ({} songs)\n\n\
         Baseline: {}\n\nBest: {}\n\n\
         ## Changed settings\n\n{}\n",
        start.elapsed().as_secs_f32() / 60.0,
        baseline_score,
        best_score,
        improved,
        baseline_all.songs,
        format_metrics(&baseline_all, default_timing),
        best_all.songs,
        format_metrics(&best_all, best_timing),
        validation.len(),
        format_metrics(&default_val, default_timing),
        format_metrics(&best_val, best_timing),
        if changed.is_empty() {
            "- none".to_string()
        } else {
            changed.join("\n")
        }
    );
    fs::write(&report_path, &report).map_err(|e| format!("{report_path:?}: {e}"))?;
    println!(
        "\nBaseline full: {}",
        format_metrics(&baseline_all, default_timing)
    );
    println!("Best full:     {}", format_metrics(&best_all, best_timing));
    println!("Report: {}", report_path.display());
    println!("Best settings: {}", best_path.display());

    if improved {
        if apply {
            match apply_defaults(&manifest, &current) {
                Ok(message) => println!("{message}"),
                Err(message) => println!("Not applied: {message}"),
            }
        } else {
            println!("Run again with --apply to write these values into src/analysis/tuning.rs.");
        }
    } else {
        println!("No improvement over the current defaults; nothing applied.");
    }
    tuning::reset();
    Ok(())
}

fn humantime(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 3600 {
        format!("{} h {} min", seconds / 3600, (seconds % 3600) / 60)
    } else {
        format!("{seconds} s")
    }
}
