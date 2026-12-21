//! Real Karaoke model test on the host CPU.
//!
//! Set `CHORDAI_KARAOKE_MODEL_DIR` to the folder with `vocals.fp16.onnx` and
//! `accompaniment.fp16.onnx`, `CHORDAI_KARAOKE_CLIP` to an audio file, and
//! `CHORDAI_KARAOKE_OUT` to an empty output folder. Then run:
//! `cargo test --release -p chordai-app --test karaoke_engine -- --ignored --nocapture`

use std::path::{Path, PathBuf};

use chordai_core::audio::decode_stereo_raw;

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
#[ignore = "real karaoke model; needs host libs, model files, clip and output folder"]
fn benchmark_karaoke_clip() {
    let model_dir = PathBuf::from(
        std::env::var("CHORDAI_KARAOKE_MODEL_DIR")
            .expect("set CHORDAI_KARAOKE_MODEL_DIR"),
    );
    let clip = PathBuf::from(
        std::env::var("CHORDAI_KARAOKE_CLIP").expect("set CHORDAI_KARAOKE_CLIP"),
    );
    let out = PathBuf::from(
        std::env::var("CHORDAI_KARAOKE_OUT").expect("set CHORDAI_KARAOKE_OUT"),
    );
    assert!(
        chordai_app::stems_engine::karaoke_available(),
        "host karaoke libs missing"
    );
    std::fs::create_dir_all(&out).unwrap();
    let work = workspace()
        .join("target/karaoke-tests")
        .join(format!("run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let raw = work.join("input.raw");
    let prepared = work.join("prepared.raw");
    let rate = decode_stereo_raw(&clip, &raw).unwrap();
    chordai_app::stems_engine::prepare_input(&raw, rate, 2, &prepared, &mut |_, _| true)
        .unwrap();
    let started = std::time::Instant::now();
    let frames = chordai_app::stems_engine::separate_karaoke(
        &model_dir.join("vocals.fp16.onnx"),
        &model_dir.join("accompaniment.fp16.onnx"),
        &prepared,
        &out.join("vocals.wav"),
        &out.join("other.wav"),
        4,
        &mut |_, _| true,
    )
    .unwrap();
    let elapsed = started.elapsed().as_secs_f32();
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = status
        .lines()
        .find(|line| line.starts_with("VmHWM:"))
        .unwrap_or("VmHWM: unknown");
    eprintln!(
        "karaoke {frames} frames separated in {elapsed:.1}s, {peak}",
    );
    assert!(Path::new(&out.join("vocals.wav")).is_file());
    assert!(Path::new(&out.join("other.wav")).is_file());
    let _ = std::fs::remove_dir_all(&work);
}
