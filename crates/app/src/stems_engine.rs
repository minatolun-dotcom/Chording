//! Runtime loader for the C++ stem separation engine (`libsdengine.so`).
//!
//! The engine is built from `third_party` sources by
//! `scripts/build-stems-engine.sh` and loaded with `libloading`, so the app
//! still starts (and stays usable without stems) when the library is absent,
//! for example on 32-bit phones. All engine calls are serialised through one
//! mutex because the engine holds one loaded model and one active job.
//!
//! Karaoke mode uses a separate, smaller Spleeter model through the
//! sherpa-onnx C API (`libsherpa-onnx-c-api.so` and `libonnxruntime.so`).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

type ProgressCallback = extern "C" fn(f32, *const c_char, *mut c_void) -> c_int;

type LoadModel = unsafe extern "C" fn(*const c_char) -> c_int;
type PrepareInput = unsafe extern "C" fn(
    *const c_char,
    c_int,
    c_int,
    *const c_char,
    ProgressCallback,
    *mut c_void,
) -> c_int;
type Separate = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    c_int,
    c_int,
    c_int,
    ProgressCallback,
    *mut c_void,
) -> c_int;
type VoidFn = unsafe extern "C" fn();
type CancelledFn = unsafe extern "C" fn() -> c_int;
type LastError = unsafe extern "C" fn(*mut c_char, c_int) -> c_int;

struct Engine {
    _library: libloading::Library,
    load_model: LoadModel,
    prepare_input: PrepareInput,
    separate: Separate,
    request_cancel: VoidFn,
    was_cancelled: CancelledFn,
    last_error: LastError,
}

// The engine is only used while holding LOCK, and the library stays loaded for
// the life of the process.
unsafe impl Send for Engine {}
unsafe impl Sync for Engine {}

static ENGINE: OnceLock<Option<Engine>> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());

fn library_path() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        Some(PathBuf::from("libsdengine.so"))
    }
    #[cfg(not(target_os = "android"))]
    {
        if let Ok(path) = std::env::var("CHORDAI_STEMS_LIB")
            && !path.is_empty()
        {
            return Some(PathBuf::from(path));
        }
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let host = manifest.join("../../target/stems-engine/host/libsdengine.so");
        if host.is_file() {
            return Some(host);
        }
        let installed = manifest.join("libs/host/libsdengine.so");
        if installed.is_file() {
            return Some(installed);
        }
        None
    }
}

fn load_engine() -> Option<Engine> {
    let path = library_path()?;
    let result = (|| -> Result<Engine, String> {
        unsafe {
            let library = libloading::Library::new(&path)
                .map_err(|error| format!("could not load {}: {error}", path.display()))?;
            let load_model = *library
                .get::<LoadModel>(b"sd_load_model\0")
                .map_err(|error| format!("missing sd_load_model: {error}"))?;
            let prepare_input = *library
                .get::<PrepareInput>(b"sd_prepare_input\0")
                .map_err(|error| format!("missing sd_prepare_input: {error}"))?;
            let separate = *library
                .get::<Separate>(b"sd_separate\0")
                .map_err(|error| format!("missing sd_separate: {error}"))?;
            let request_cancel = *library
                .get::<VoidFn>(b"sd_request_cancel\0")
                .map_err(|error| format!("missing sd_request_cancel: {error}"))?;
            let was_cancelled = *library
                .get::<CancelledFn>(b"sd_was_cancelled\0")
                .map_err(|error| format!("missing sd_was_cancelled: {error}"))?;
            let last_error = *library
                .get::<LastError>(b"sd_last_error\0")
                .map_err(|error| format!("missing sd_last_error: {error}"))?;
            Ok(Engine {
                _library: library,
                load_model,
                prepare_input,
                separate,
                request_cancel,
                was_cancelled,
                last_error,
            })
        }
    })();
    match result {
        Ok(engine) => Some(engine),
        Err(reason) => {
            log::info!("Stem engine is not available: {reason}");
            None
        }
    }
}

fn engine() -> Option<&'static Engine> {
    ENGINE.get_or_init(load_engine).as_ref()
}

fn unsupported() -> String {
    "Stems are not supported on this phone.".to_string()
}

fn error_message(engine: &Engine) -> String {
    let mut buffer = [0u8; 512];
    let count =
        unsafe { (engine.last_error)(buffer.as_mut_ptr() as *mut c_char, buffer.len() as c_int) };
    let length = (count.max(0) as usize).min(buffer.len());
    let message = String::from_utf8_lossy(&buffer[..length]).into_owned();
    if message.is_empty() {
        "Stem separation failed.".to_string()
    } else {
        message
    }
}

/// True when the native engine library is present and loadable.
pub fn available() -> bool {
    engine().is_some()
}

/// Load the weights once. Safe to call again with the same path.
pub fn load_model(path: &Path) -> Result<(), String> {
    let engine = engine().ok_or_else(unsupported)?;
    let _guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let cpath = CString::new(path.to_string_lossy().as_bytes())
        .map_err(|_| "The model path is not valid.".to_string())?;
    let code = unsafe { (engine.load_model)(cpath.as_ptr()) };
    if code == 0 {
        Ok(())
    } else {
        Err(error_message(engine))
    }
}

struct ProgressContext<'a> {
    callback: &'a mut dyn FnMut(f32, &str) -> bool,
}

extern "C" fn progress_trampoline(fraction: f32, stage: *const c_char, user: *mut c_void) -> c_int {
    if user.is_null() {
        return 0;
    }
    let context = unsafe { &mut *(user as *mut ProgressContext<'_>) };
    let stage = if stage.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(stage) }.to_str().unwrap_or("")
    };
    let keep_going = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        (context.callback)(fraction, stage)
    }))
    .unwrap_or(false);
    if keep_going { 1 } else { 0 }
}

/// Convert decoded raw audio (interleaved f32 at `sample_rate` and `channels`)
/// into the engine's prepared format: interleaved stereo f32 at 44.1 kHz.
/// `progress` returns false to cancel.
pub fn prepare_input(
    raw: &Path,
    sample_rate: u32,
    channels: u8,
    out: &Path,
    progress: &mut dyn FnMut(f32, &str) -> bool,
) -> Result<(), String> {
    let engine = engine().ok_or_else(unsupported)?;
    let _guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let raw = CString::new(raw.to_string_lossy().as_bytes())
        .map_err(|_| "The audio path is not valid.".to_string())?;
    let out = CString::new(out.to_string_lossy().as_bytes())
        .map_err(|_| "The audio path is not valid.".to_string())?;
    let mut context = ProgressContext { callback: progress };
    let code = unsafe {
        (engine.prepare_input)(
            raw.as_ptr(),
            sample_rate as c_int,
            channels as c_int,
            out.as_ptr(),
            progress_trampoline,
            &mut context as *mut ProgressContext<'_> as *mut c_void,
        )
    };
    if code == 0 {
        Ok(())
    } else {
        Err(error_message(engine))
    }
}

/// Separate a prepared input into the six stem WAVs in `out_dir`. `progress`
/// returns false to cancel. Returns `Ok(true)` when the run was cancelled.
pub fn separate(
    prepared: &Path,
    out_dir: &Path,
    threads: u32,
    shifts: u32,
    gpu: bool,
    progress: &mut dyn FnMut(f32, &str) -> bool,
) -> Result<bool, String> {
    let engine = engine().ok_or_else(unsupported)?;
    let _guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let prepared = CString::new(prepared.to_string_lossy().as_bytes())
        .map_err(|_| "The audio path is not valid.".to_string())?;
    let out_dir = CString::new(out_dir.to_string_lossy().as_bytes())
        .map_err(|_| "The output path is not valid.".to_string())?;
    let mut context = ProgressContext { callback: progress };
    let code = unsafe {
        (engine.separate)(
            prepared.as_ptr(),
            out_dir.as_ptr(),
            threads.max(1) as c_int,
            0,
            if gpu { 1 } else { 0 },
            shifts.clamp(1, 8) as c_int,
            progress_trampoline,
            &mut context as *mut ProgressContext<'_> as *mut c_void,
        )
    };
    if code == 0 {
        return Ok(false);
    }
    let cancelled = unsafe { (engine.was_cancelled)() != 0 };
    let message = error_message(engine);
    if cancelled || message == "Cancelled" {
        Ok(true)
    } else {
        Err(message)
    }
}

#[repr(C)]
struct SpleeterModelConfig {
    vocals: *const c_char,
    accompaniment: *const c_char,
}

#[repr(C)]
struct UvrModelConfig {
    model: *const c_char,
}

#[repr(C)]
struct SourceSeparationModelConfig {
    spleeter: SpleeterModelConfig,
    uvr: UvrModelConfig,
    num_threads: c_int,
    debug: c_int,
    provider: *const c_char,
}

#[repr(C)]
struct SourceSeparationConfig {
    model: SourceSeparationModelConfig,
}

#[repr(C)]
struct SourceSeparationStem {
    samples: *mut *mut f32,
    num_channels: c_int,
    n: c_int,
}

#[repr(C)]
struct SourceSeparationOutput {
    stems: *const SourceSeparationStem,
    num_stems: c_int,
    sample_rate: c_int,
}

#[repr(C)]
struct OfflineSourceSeparation {
    _private: [u8; 0],
}

type CreateSourceSeparation = unsafe extern "C" fn(
    *const SourceSeparationConfig,
) -> *const OfflineSourceSeparation;
type DestroySourceSeparation = unsafe extern "C" fn(*const OfflineSourceSeparation);
type ProcessSourceSeparation = unsafe extern "C" fn(
    *const OfflineSourceSeparation,
    *const *const f32,
    c_int,
    c_int,
    c_int,
    Option<extern "C" fn(c_int, c_int, *mut c_void) -> c_int>,
    *mut c_void,
) -> *const SourceSeparationOutput;
type DestroySourceSeparationOutput = unsafe extern "C" fn(*const SourceSeparationOutput);

struct KaraokeApi {
    _ort: libloading::Library,
    _library: libloading::Library,
    create: CreateSourceSeparation,
    destroy: DestroySourceSeparation,
    process: ProcessSourceSeparation,
    destroy_output: DestroySourceSeparationOutput,
}

unsafe impl Send for KaraokeApi {}
unsafe impl Sync for KaraokeApi {}

static KARAOKE_API: OnceLock<Option<KaraokeApi>> = OnceLock::new();

fn karaoke_library_path() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        Some(PathBuf::from("libsherpa-onnx-c-api.so"))
    }
    #[cfg(not(target_os = "android"))]
    {
        if let Ok(path) = std::env::var("CHORDAI_KARAOKE_LIB")
            && !path.is_empty()
        {
            return Some(PathBuf::from(path));
        }
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let host = manifest.join("../../target/stems-engine/host/libsherpa-onnx-c-api.so");
        if host.is_file() {
            return Some(host);
        }
        None
    }
}

fn load_karaoke_api() -> Option<KaraokeApi> {
    let path = karaoke_library_path()?;
    let result = (|| -> Result<KaraokeApi, String> {
        unsafe {
            #[cfg(target_os = "android")]
            let ort = libloading::Library::new("libonnxruntime.so")
                .map_err(|error| format!("could not load libonnxruntime.so: {error}"))?;
            #[cfg(not(target_os = "android"))]
            let ort = libloading::Library::new(
                path.parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join("libonnxruntime.so"),
            )
            .map_err(|error| format!("could not load libonnxruntime.so: {error}"))?;
            let library = libloading::Library::new(&path)
                .map_err(|error| format!("could not load {}: {error}", path.display()))?;
            let create = *library
                .get::<CreateSourceSeparation>(b"SherpaOnnxCreateOfflineSourceSeparation\0")
                .map_err(|error| format!("missing source separation create: {error}"))?;
            let destroy = *library
                .get::<DestroySourceSeparation>(b"SherpaOnnxDestroyOfflineSourceSeparation\0")
                .map_err(|error| format!("missing source separation destroy: {error}"))?;
            let process = *library
                .get::<ProcessSourceSeparation>(
                    b"SherpaOnnxOfflineSourceSeparationProcessWithCallback\0",
                )
                .map_err(|error| format!("missing source separation process: {error}"))?;
            let destroy_output = *library
                .get::<DestroySourceSeparationOutput>(
                    b"SherpaOnnxDestroySourceSeparationOutput\0",
                )
                .map_err(|error| format!("missing source separation output destroy: {error}"))?;
            Ok(KaraokeApi {
                _ort: ort,
                _library: library,
                create,
                destroy,
                process,
                destroy_output,
            })
        }
    })();
    match result {
        Ok(api) => Some(api),
        Err(reason) => {
            log::info!("Karaoke engine is not available: {reason}");
            None
        }
    }
}

fn karaoke_api() -> Option<&'static KaraokeApi> {
    KARAOKE_API.get_or_init(load_karaoke_api).as_ref()
}

/// True when the small Karaoke engine is present and loadable.
pub fn karaoke_available() -> bool {
    karaoke_api().is_some()
}

struct KaraokeProgressContext<'a> {
    callback: &'a mut dyn FnMut(f32, &str) -> bool,
}

extern "C" fn karaoke_progress_trampoline(
    done: c_int,
    total: c_int,
    user: *mut c_void,
) -> c_int {
    if !user.is_null() {
        let context = unsafe { &mut *(user as *mut KaraokeProgressContext<'_>) };
        let fraction = if total > 0 {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (context.callback)(fraction, "Separating")
        }));
    }
    // sherpa-onnx currently ignores this return value.
    0
}

/// Split prepared stereo audio into vocals and instrumental with the small
/// Spleeter model. Returns the number of frames written to both WAVs.
pub fn separate_karaoke(
    vocals_model: &Path,
    accompaniment_model: &Path,
    prepared: &Path,
    vocals_out: &Path,
    instrumental_out: &Path,
    threads: u32,
    progress: &mut dyn FnMut(f32, &str) -> bool,
) -> Result<usize, String> {
    let api = karaoke_api().ok_or_else(|| "Karaoke is not supported on this phone.".to_string())?;
    let vocals_model = CString::new(vocals_model.to_string_lossy().as_bytes())
        .map_err(|_| "The karaoke model path is not valid.".to_string())?;
    let accompaniment_model = CString::new(accompaniment_model.to_string_lossy().as_bytes())
        .map_err(|_| "The karaoke model path is not valid.".to_string())?;
    let bytes = std::fs::read(prepared)
        .map_err(|err| format!("Could not read the prepared audio: {err}"))?;
    if bytes.len() % 8 != 0 || bytes.is_empty() {
        return Err("The prepared audio is damaged.".to_string());
    }
    let frames = bytes.len() / 8;
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for samples in bytes.chunks_exact(8) {
        left.push(f32::from_le_bytes([samples[0], samples[1], samples[2], samples[3]]));
        right.push(f32::from_le_bytes([samples[4], samples[5], samples[6], samples[7]]));
    }
    drop(bytes);

    let mut config: SourceSeparationConfig = unsafe { std::mem::zeroed() };
    config.model.spleeter.vocals = vocals_model.as_ptr();
    config.model.spleeter.accompaniment = accompaniment_model.as_ptr();
    config.model.num_threads = threads.max(1) as c_int;
    config.model.debug = 0;
    config.model.provider = c"cpu".as_ptr();
    let engine = unsafe { (api.create)(&config) };
    if engine.is_null() {
        return Err("Could not load the karaoke model.".to_string());
    }

    let channels = [left.as_ptr(), right.as_ptr()];
    let mut context = KaraokeProgressContext { callback: progress };
    let output = unsafe {
        (api.process)(
            engine,
            channels.as_ptr(),
            2,
            frames as c_int,
            44_100,
            Some(karaoke_progress_trampoline),
            &mut context as *mut KaraokeProgressContext<'_> as *mut c_void,
        )
    };
    let result = (|| -> Result<usize, String> {
        if output.is_null() {
            return Err("The karaoke model did not finish.".to_string());
        }
        let output = unsafe { &*output };
        if output.num_stems < 2 || output.sample_rate != 44_100 {
            return Err("The karaoke model returned unexpected output.".to_string());
        }
        let stems = unsafe { std::slice::from_raw_parts(output.stems, output.num_stems as usize) };
        let vocals = &stems[0];
        let instrumental = &stems[1];
        for stem in [vocals, instrumental] {
            if stem.num_channels < 2 || stem.n <= 0 || stem.samples.is_null() {
                return Err("The karaoke model returned empty tracks.".to_string());
            }
            let pointers = unsafe { std::slice::from_raw_parts(stem.samples, stem.num_channels as usize) };
            if pointers[0].is_null() || pointers[1].is_null() {
                return Err("The karaoke model returned empty tracks.".to_string());
            }
        }
        let frames_out = vocals.n.min(instrumental.n) as usize;
        let vocals_l = unsafe { std::slice::from_raw_parts(vocals.samples.add(0).read(), frames_out) };
        let vocals_r = unsafe { std::slice::from_raw_parts(vocals.samples.add(1).read(), frames_out) };
        let inst_l = unsafe { std::slice::from_raw_parts(instrumental.samples.add(0).read(), frames_out) };
        let inst_r = unsafe { std::slice::from_raw_parts(instrumental.samples.add(1).read(), frames_out) };
        chordai_core::stems::write_stereo_wav_planar(vocals_out, vocals_l, vocals_r)?;
        chordai_core::stems::write_stereo_wav_planar(instrumental_out, inst_l, inst_r)?;
        Ok(frames_out)
    })();
    unsafe {
        if !output.is_null() {
            (api.destroy_output)(output);
        }
        (api.destroy)(engine);
    }
    result
}

/// Ask a running preparation or separation to stop.
pub fn request_cancel() {
    if let Some(engine) = engine() {
        unsafe { (engine.request_cancel)() };
    }
}

/// Whether the last separation stopped because of a cancel request.
pub fn is_cancelled() -> bool {
    engine()
        .map(|engine| unsafe { (engine.was_cancelled)() != 0 })
        .unwrap_or(false)
}
