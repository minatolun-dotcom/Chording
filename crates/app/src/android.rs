use std::path::{Path, PathBuf};

/// Whether the current screen has somewhere to go back to. Read from the
/// native back bridge before Rust has had a chance to process a press.
#[cfg(target_os = "android")]
static BACK_NAVIGABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set by the JNI back bridge and consumed by the next frame.
#[cfg(target_os = "android")]
static BACK_PRESSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Kept so the back bridge can wake the UI thread. A repaint request is the
/// only wake-up winit acts on, and `egui::Context` is safe to use off-thread.
#[cfg(target_os = "android")]
static CONTEXT: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();

/// Remember the UI context so back presses can wake the event loop.
#[cfg(target_os = "android")]
pub fn listen_for_back(ctx: &eframe::egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}

/// Tell the activity whether a back press can be handled inside the app.
#[cfg(target_os = "android")]
pub fn set_back_navigable(navigable: bool) {
    BACK_NAVIGABLE.store(navigable, std::sync::atomic::Ordering::Relaxed);
}

/// Take a back press forwarded by the activity, if one is waiting.
#[cfg(target_os = "android")]
pub fn take_back_press() -> bool {
    BACK_PRESSED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// JNI entry point for `MainActivity.nativeBack()`.
///
/// Returning `true` keeps the activity alive so the UI can leave the current
/// screen; `false` lets Android finish it when the app is already at the root.
///
/// `super.dispatchKeyEvent` does not reach the native input queue, so the press
/// is recorded here and a repaint wakes the loop instead.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_chordairust_app_MainActivity_nativeBack(
    _env: jni::sys::JNIEnv,
    _class: jni::sys::jclass,
) -> jni::sys::jboolean {
    if !BACK_NAVIGABLE.load(std::sync::atomic::Ordering::Relaxed) {
        return jni::sys::JNI_FALSE;
    }
    BACK_PRESSED.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
    jni::sys::JNI_TRUE
}

/// Whether the app may record from the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicPermission {
    /// Not asked yet, so the tuner offers the prompt.
    Unknown,
    Granted,
    Denied,
    /// This build cannot record at all (no microphone on desktop).
    Unavailable,
}

#[cfg(target_os = "android")]
#[repr(u8)]
#[derive(Clone, Copy)]
enum PermissionCode {
    Unknown = 0,
    Granted = 1,
    Denied = 2,
}

#[cfg(target_os = "android")]
static MIC_PERMISSION: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(PermissionCode::Unknown as u8);

/// Whether the prompt has been shown this session. Android reports a
/// never-granted permission as denied, which would hide the first invitation
/// behind a "microphone is off" card.
#[cfg(target_os = "android")]
static MIC_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The activity, kept so microphone calls can be posted to the Java thread.
#[cfg(target_os = "android")]
static APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> =
    std::sync::OnceLock::new();

/// Remember the activity once, at startup.
#[cfg(target_os = "android")]
pub fn remember_app(app: &winit::platform::android::activity::AndroidApp) {
    let _ = APP.set(app.clone());
}

/// Samples the Java reader has handed over and Rust has not consumed yet.
#[cfg(target_os = "android")]
fn mic_queue() -> &'static std::sync::Mutex<std::collections::VecDeque<f32>> {
    static QUEUE: std::sync::OnceLock<std::sync::Mutex<std::collections::VecDeque<f32>>> =
        std::sync::OnceLock::new();
    QUEUE.get_or_init(|| {
        std::sync::Mutex::new(std::collections::VecDeque::with_capacity(MIC_QUEUE_LIMIT))
    })
}

#[cfg(target_os = "android")]
const MIC_QUEUE_LIMIT: usize = 16_384;

/// The current microphone permission, as last reported by Android.
#[cfg(target_os = "android")]
pub fn mic_permission() -> MicPermission {
    match MIC_PERMISSION.load(std::sync::atomic::Ordering::Relaxed) {
        value if value == PermissionCode::Granted as u8 => MicPermission::Granted,
        value if value == PermissionCode::Denied as u8 => MicPermission::Denied,
        _ => MicPermission::Unknown,
    }
}

#[cfg(not(target_os = "android"))]
pub fn mic_permission() -> MicPermission {
    MicPermission::Unavailable
}

/// Ask the activity whether recording is already allowed. Called once at
/// startup so a previously granted permission does not need a second tap.
#[cfg(target_os = "android")]
pub fn refresh_mic_permission() {
    use jni::objects::JObject;
    use jni::refs::Global;
    use jni::{JValue, jni_sig, jni_str};

    let Some(app) = APP.get() else {
        return;
    };
    let vm_ptr = app.vm_as_ptr() as usize;
    let activity_ptr = app.activity_as_ptr() as usize;
    if vm_ptr == 0 || activity_ptr == 0 {
        return;
    }
    let outcome = std::panic::catch_unwind(|| -> Result<i32, jni::errors::Error> {
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
        vm.attach_current_thread(|env| -> Result<i32, jni::errors::Error> {
            let raw_activity = activity_ptr as jni::sys::jobject;
            // SAFETY: the activity pointer is valid while the app lives.
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
            let permission = env.new_string("android.permission.RECORD_AUDIO")?;
            env.call_method(
                &*activity,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::from(&permission)],
            )?
            .i()
        })
    });
    if let Ok(Ok(code)) = outcome {
        let asked = MIC_ASKED.load(std::sync::atomic::Ordering::Relaxed);
        let value = if code == 0 {
            PermissionCode::Granted
        } else if asked {
            PermissionCode::Denied
        } else {
            PermissionCode::Unknown
        };
        MIC_PERMISSION.store(value as u8, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(not(target_os = "android"))]
pub fn refresh_mic_permission() {}

/// Show Android's microphone prompt. The answer arrives in `nativePermission`.
#[cfg(target_os = "android")]
pub fn request_mic() {
    use jni::objects::JObject;
    use jni::refs::Global;
    use jni::{JValue, jni_sig, jni_str};

    let Some(owned) = APP.get().cloned() else {
        return;
    };
    MIC_ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
    let handle = owned.clone();
    owned.run_on_java_main_thread(Box::new(move || {
        let vm_ptr = handle.vm_as_ptr() as usize;
        let activity_ptr = handle.activity_as_ptr() as usize;
        if vm_ptr == 0 || activity_ptr == 0 {
            return;
        }
        let outcome = std::panic::catch_unwind(|| -> Result<(), jni::errors::Error> {
            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
            vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
                let raw_activity = activity_ptr as jni::sys::jobject;
                // SAFETY: the activity pointer is valid while the app lives.
                let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioRecorder"),
                    jni_str!("requestPermission"),
                    jni_sig!("(Landroid/app/Activity;)V"),
                    &[JValue::Object(&*activity)],
                )?;
                Ok(())
            })
        });
        if let Err(error) = outcome {
            log::warn!("could not ask for the microphone: {error:?}");
        }
    }));
}

#[cfg(not(target_os = "android"))]
pub fn request_mic() {}

/// Start the Java capture thread at `sample_rate` Hz, mono.
#[cfg(target_os = "android")]
pub fn mic_start(sample_rate: i32) -> Result<(), String> {
    use jni::JValue;
    use jni::{jni_sig, jni_str};

    let owned = APP
        .get()
        .cloned()
        .ok_or_else(|| "Android is not ready".to_string())?;
    let handle = owned.clone();
    owned.run_on_java_main_thread(Box::new(move || {
        let vm_ptr = handle.vm_as_ptr() as usize;
        if vm_ptr == 0 {
            return;
        }
        let outcome = std::panic::catch_unwind(|| -> Result<(), jni::errors::Error> {
            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
            vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioRecorder"),
                    jni_str!("start"),
                    jni_sig!("(I)V"),
                    &[JValue::Int(sample_rate)],
                )?;
                Ok(())
            })
        });
        if let Err(error) = outcome {
            log::warn!("could not start the microphone: {error:?}");
        }
    }));
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub fn mic_start(_sample_rate: i32) -> Result<(), String> {
    Err("this build cannot record".to_string())
}

/// Stop capture and release the microphone.
#[cfg(target_os = "android")]
pub fn mic_stop() {
    use jni::{jni_sig, jni_str};

    let Some(owned) = APP.get().cloned() else {
        return;
    };
    let handle = owned.clone();
    owned.run_on_java_main_thread(Box::new(move || {
        let vm_ptr = handle.vm_as_ptr() as usize;
        if vm_ptr == 0 {
            return;
        }
        let outcome = std::panic::catch_unwind(|| -> Result<(), jni::errors::Error> {
            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
            vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioRecorder"),
                    jni_str!("stop"),
                    jni_sig!("()V"),
                    &[],
                )?;
                Ok(())
            })
        });
        if let Err(error) = outcome {
            log::warn!("could not stop the microphone: {error:?}");
        }
    }));
}

#[cfg(not(target_os = "android"))]
pub fn mic_stop() {}

/// Take the samples captured since the last call, as -1..1 mono audio.
#[cfg(target_os = "android")]
pub fn mic_drain(out: &mut Vec<f32>) {
    if let Ok(mut queue) = mic_queue().lock() {
        out.extend(queue.drain(..));
        if out.len() > MIC_QUEUE_LIMIT {
            out.drain(..out.len() - MIC_QUEUE_LIMIT);
        }
    }
}

#[cfg(not(target_os = "android"))]
pub fn mic_drain(_out: &mut Vec<f32>) {}

/// JNI entry point for `AudioRecorder.nativeSamples`.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_chordairust_app_AudioRecorder_nativeSamples<'local>(
    mut unowned: jni::EnvUnowned<'local>,
    _class: jni::objects::JClass<'local>,
    data: jni::objects::JShortArray<'local>,
    count: jni::sys::jint,
) {
    use jni::errors::ThrowRuntimeExAndDefault;

    unowned
        .with_env(|env| -> jni::errors::Result<()> {
            let count = count.max(0) as usize;
            if count == 0 || count > 8192 {
                return Ok(());
            }
            let mut samples = vec![0i16; count];
            data.get_region(env, 0, &mut samples)?;
            if let Ok(mut queue) = mic_queue().lock() {
                for sample in samples {
                    if queue.len() >= MIC_QUEUE_LIMIT {
                        queue.pop_front();
                    }
                    queue.push_back(sample as f32 / i16::MAX as f32);
                }
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// JNI entry point for `AudioRecorder.nativePermission`.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_chordairust_app_AudioRecorder_nativePermission(
    _unowned: jni::EnvUnowned,
    _class: jni::objects::JClass,
    granted: jni::sys::jboolean,
) {
    let code = if granted == jni::sys::JNI_TRUE {
        PermissionCode::Granted
    } else {
        PermissionCode::Denied
    };
    MIC_ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
    MIC_PERMISSION.store(code as u8, std::sync::atomic::Ordering::Relaxed);
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// One short tick when a string comes into tune.
#[cfg(target_os = "android")]
pub fn haptic_tap() {
    use jni::objects::JObject;
    use jni::refs::Global;
    use jni::{JValue, jni_sig, jni_str};

    let Some(app) = APP.get() else {
        return;
    };
    let vm_ptr = app.vm_as_ptr() as usize;
    let activity_ptr = app.activity_as_ptr() as usize;
    if vm_ptr == 0 || activity_ptr == 0 {
        return;
    }
    let outcome = std::panic::catch_unwind(|| -> Result<(), jni::errors::Error> {
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
        vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
            let raw_activity = activity_ptr as jni::sys::jobject;
            // SAFETY: the activity pointer is valid while the app lives.
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
            env.call_static_method(
                jni_str!("com/chordairust/app/Haptics"),
                jni_str!("tap"),
                jni_sig!("(Landroid/content/Context;)V"),
                &[JValue::Object(&*activity)],
            )?;
            Ok(())
        })
    });
    if let Err(error) = outcome {
        log::warn!("could not tap the vibrator: {error:?}");
    }
}

#[cfg(not(target_os = "android"))]
pub fn haptic_tap() {}

/// Play a short reference pitch for the tuner.
#[cfg(all(target_os = "android", not(feature = "revert-to-old-design")))]
pub fn play_tone(frequency: f32) {
    use jni::{JValue, jni_sig, jni_str};

    let Some(app) = APP.get() else {
        return;
    };
    let vm_ptr = app.vm_as_ptr() as usize;
    if vm_ptr == 0 {
        return;
    }
    let outcome = std::panic::catch_unwind(|| -> Result<(), jni::errors::Error> {
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
        vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
            env.call_static_method(
                jni_str!("com/chordairust/app/TonePlayer"),
                jni_str!("play"),
                jni_sig!("(F)V"),
                &[JValue::Float(frequency)],
            )?;
            Ok(())
        })
    });
    if let Err(error) = outcome {
        log::warn!("could not play the reference tone: {error:?}");
    }
}

/// System-bar insets, already converted to egui points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// The directory where the Android picker drops imported files.
pub fn inbox_path(root: &Path) -> PathBuf {
    root.join("inbox")
}

/// Read the status/navigation bar insets from the Android window.
///
/// The NativeActivity surface is edge to edge on every supported release, so
/// the app keeps its own content out of the system bars. The platform reports
/// zero insets when it has already inset the surface, so this is safe to read
/// everywhere.
///
/// Returns `None` when the decor view has not been attached to a window yet —
/// this happens during `onCreate`, so callers must retry after the first frame
/// rather than treating the missing insets as zero.
#[cfg(target_os = "android")]
pub fn system_insets(app: &winit::platform::android::activity::AndroidApp) -> Option<Insets> {
    use jni::objects::JObject;
    use jni::refs::Global;
    use jni::{jni_sig, jni_str};

    let density = (app.config().density().unwrap_or(160) as f32 / 160.0).max(1.0);
    let vm_ptr = app.vm_as_ptr() as usize;
    let activity_ptr = app.activity_as_ptr() as usize;
    let fallback = Insets {
        top: 24.0,
        bottom: 24.0,
        ..Insets::default()
    };
    if vm_ptr == 0 || activity_ptr == 0 {
        return Some(fallback);
    }

    let outcome = std::panic::catch_unwind(
        || -> Result<Option<(i32, i32, i32, i32)>, jni::errors::Error> {
            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
            vm.attach_current_thread(
                |env| -> Result<Option<(i32, i32, i32, i32)>, jni::errors::Error> {
                    let raw_activity = activity_ptr as jni::sys::jobject;
                    // SAFETY: `activity_as_ptr` returns a JNI reference owned by the activity.
                    let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
                    let window = env
                        .call_method(
                            &*activity,
                            jni_str!("getWindow"),
                            jni_sig!("()Landroid/view/Window;"),
                            &[],
                        )?
                        .l()?;
                    let decor = env
                        .call_method(
                            &window,
                            jni_str!("getDecorView"),
                            jni_sig!("()Landroid/view/View;"),
                            &[],
                        )?
                        .l()?;
                    let insets = env
                        .call_method(
                            &decor,
                            jni_str!("getRootWindowInsets"),
                            jni_sig!("()Landroid/view/WindowInsets;"),
                            &[],
                        )?
                        .l()?;
                    if insets.as_raw().is_null() {
                        return Ok(None);
                    }
                    let top = env
                        .call_method(
                            &insets,
                            jni_str!("getSystemWindowInsetTop"),
                            jni_sig!("()I"),
                            &[],
                        )?
                        .i()?;
                    let right = env
                        .call_method(
                            &insets,
                            jni_str!("getSystemWindowInsetRight"),
                            jni_sig!("()I"),
                            &[],
                        )?
                        .i()?;
                    let bottom = env
                        .call_method(
                            &insets,
                            jni_str!("getSystemWindowInsetBottom"),
                            jni_sig!("()I"),
                            &[],
                        )?
                        .i()?;
                    let left = env
                        .call_method(
                            &insets,
                            jni_str!("getSystemWindowInsetLeft"),
                            jni_sig!("()I"),
                            &[],
                        )?
                        .i()?;
                    Ok(Some((top, right, bottom, left)))
                },
            )
        },
    );

    match outcome {
        Ok(Ok(Some((top, right, bottom, left)))) => Some(Insets {
            top: (top as f32 / density).max(24.0),
            right: (right as f32 / density).max(0.0),
            bottom: (bottom as f32 / density).max(0.0),
            left: (left as f32 / density).max(0.0),
        }),
        Ok(Ok(None)) => None,
        _ => {
            log::warn!("could not read Android system bar insets; using a safe fallback");
            Some(fallback)
        }
    }
}

#[cfg(target_os = "android")]
pub fn launch_picker(
    app: &winit::platform::android::activity::AndroidApp,
    inbox: &Path,
) -> Result<(), String> {
    use jni::objects::JObject;
    use jni::refs::Global;
    use jni::{JValue, jni_sig, jni_str};

    // Keep an owned handle alive inside the callback: the raw pointers returned by
    // `AndroidApp` are only valid while a handle exists.
    let owned = app.clone();
    let inbox = inbox.to_string_lossy().into_owned();

    app.run_on_java_main_thread(Box::new(move || {
        let vm_ptr = owned.vm_as_ptr() as usize;
        let activity_ptr = owned.activity_as_ptr() as usize;
        if vm_ptr == 0 || activity_ptr == 0 {
            log::error!("Android VM or activity pointer is unavailable");
            return;
        }

        let outcome = std::panic::catch_unwind(|| -> Result<(), String> {
            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
            vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
                let raw_activity = activity_ptr as jni::sys::jobject;
                // SAFETY: `activity_as_ptr` returns an unowned global reference.
                let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };

                let intent =
                    env.new_object(jni_str!("android/content/Intent"), jni_sig!("()V"), &[])?;
                let class_name = env.new_string("com.chordairust.app.ImportActivity")?;
                env.call_method(
                    &intent,
                    jni_str!("setClassName"),
                    jni_sig!(
                        "(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;"
                    ),
                    &[JValue::Object(&*activity), JValue::from(&class_name)],
                )?;
                // Single source of truth for the inbox directory: pass the Rust
                // path to the Java activity instead of duplicating the layout.
                let key = env.new_string("inbox_path")?;
                let value = env.new_string(&inbox)?;
                env.call_method(
                    &intent,
                    jni_str!("putExtra"),
                    jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
                    &[JValue::from(&key), JValue::from(&value)],
                )?;
                env.call_method(
                    &*activity,
                    jni_str!("startActivity"),
                    jni_sig!("(Landroid/content/Intent;)V"),
                    &[JValue::Object(&intent)],
                )?;
                Ok(())
            })
            .map_err(|err| format!("could not start the picker: {err}"))
        });

        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(err)) => log::error!("{err}"),
            Err(_) => log::error!("panic while starting the Android picker"),
        }
    }));

    Ok(())
}

/// Copy the downloaded APK into a PackageInstaller session before the user
/// asks to install it. The copy is the slow part of opening the system
/// installer, so doing it once the download is ready makes the Install tap
/// feel immediate. Failure is silent: `install_apk` still copies on demand.
#[cfg(target_os = "android")]
pub fn prepare_apk(app: &winit::platform::android::activity::AndroidApp, apk: &Path) {
    use jni::objects::JObject;
    use jni::refs::Global;
    use jni::{JValue, jni_sig, jni_str};

    let path = apk.to_string_lossy().into_owned();
    let vm_ptr = app.vm_as_ptr() as usize;
    let activity_ptr = app.activity_as_ptr() as usize;
    if vm_ptr == 0 || activity_ptr == 0 {
        return;
    }

    // FindClass needs the app's class loader, so this must run on the Java
    // main thread rather than on the updater's worker.
    app.run_on_java_main_thread(Box::new(move || {
        let outcome = std::panic::catch_unwind(|| -> Result<(), jni::errors::Error> {
            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
            vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
                let raw_activity = activity_ptr as jni::sys::jobject;
                // SAFETY: the activity pointer is valid while the app lives.
                let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
                let path = env.new_string(path)?;
                env.call_static_method(
                    jni_str!("com/chordairust/app/UpdateInstaller"),
                    jni_str!("prepare"),
                    jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
                    &[JValue::Object(&*activity), JValue::from(&path)],
                )?;
                Ok(())
            })
        });
        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(error)) => log::warn!("could not stage the update: {error}"),
            Err(_) => log::warn!("panic while staging the update"),
        }
    }));
}

/// Hand the downloaded APK to Android's PackageInstaller.
///
/// The call is posted to the Java main thread and returns at once: waiting for
/// that thread from the UI loop froze the frame (and the Install tap) for up to
/// four seconds, which is what made the installer feel stuck. The result is
/// delivered on the returned channel and polled by the update card.
#[cfg(target_os = "android")]
pub fn install_apk(
    app: &winit::platform::android::activity::AndroidApp,
    apk: &Path,
) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
    use jni::objects::{JObject, JString};
    use jni::refs::Global;
    use jni::{JValue, jni_sig, jni_str};

    let path = apk.to_string_lossy().into_owned();
    let vm_ptr = app.vm_as_ptr() as usize;
    let activity_ptr = app.activity_as_ptr() as usize;
    if vm_ptr == 0 || activity_ptr == 0 {
        return Err("Android is not ready to install the update.".to_string());
    }

    let (sender, receiver) = std::sync::mpsc::channel();
    // Run on the Java main thread so `FindClass` uses the app's class loader;
    // a thread attached only for the call cannot see `UpdateInstaller`.
    app.run_on_java_main_thread(Box::new(move || {
        let outcome =
            std::panic::catch_unwind(|| -> Result<Result<(), String>, jni::errors::Error> {
                let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
                vm.attach_current_thread(|env| -> Result<Result<(), String>, jni::errors::Error> {
                    let raw_activity = activity_ptr as jni::sys::jobject;
                    // SAFETY: the activity pointer is valid while the app lives.
                    let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
                    let path = env.new_string(path)?;
                    let returned = env
                        .call_static_method(
                            jni_str!("com/chordairust/app/UpdateInstaller"),
                            jni_str!("install"),
                            jni_sig!(
                                "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;"
                            ),
                            &[JValue::Object(&*activity), JValue::from(&path)],
                        )?
                        .l()?;
                    if returned.as_raw().is_null() {
                        return Ok(Ok(()));
                    }
                    let message = unsafe { JString::from_raw(env, returned.as_raw()) };
                    Ok(Err(message.try_to_string(env)?))
                })
            });

        let result = match outcome {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(reason))) => Err(reason),
            Ok(Err(error)) => Err(format!("Could not start the installer: {error}")),
            Err(_) => Err("Could not start the installer.".to_string()),
        };
        let _ = sender.send(result);
    }));

    Ok(receiver)
}

/// The open-guitar-tuner web app files, bundled into the binary and written
/// into app storage for the WebView to serve.
#[cfg(all(target_os = "android", not(feature = "revert-to-old-design")))]
const TUNER_WEB_FILES: &[(&str, &[u8])] = &[
    (
        "index.html",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/index.html"
        )),
    ),
    (
        "style.css",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/style.css"
        )),
    ),
    (
        "tuner.js",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/tuner.js"
        )),
    ),
    (
        "notes.js",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/notes.js"
        )),
    ),
    (
        "utils.js",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/utils.js"
        )),
    ),
    (
        "pitch-worklet.js",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/pitch-worklet.js"
        )),
    ),
    (
        "manifest.webmanifest",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/manifest.webmanifest"
        )),
    ),
    (
        "apple-touch-icon.png",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/apple-touch-icon.png"
        )),
    ),
    (
        "icon-192.png",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/icon-192.png"
        )),
    ),
    (
        "icon-512.png",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/icon-512.png"
        )),
    ),
    (
        "icon-512-maskable.png",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/tuner/public/icon-512-maskable.png"
        )),
    ),
];

/// Directory holding the unpacked tuner web app, set at startup.
#[cfg(all(target_os = "android", not(feature = "revert-to-old-design")))]
static TUNER_WEB_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Last visibility and geometry sent to Java, so the JNI call happens only on
/// an actual change rather than every frame.
#[cfg(all(target_os = "android", not(feature = "revert-to-old-design")))]
static TUNER_WEB_LAST: std::sync::Mutex<(bool, i32, i32)> =
    std::sync::Mutex::new((false, 0, 0));

/// Write the bundled tuner web app beside the library directory.
///
/// Files are compared before writing, so an unchanged asset is not rewritten
/// on every launch. The service worker is deliberately not included: all files
/// are already local, and caching over the empty origin would fail.
#[cfg(all(target_os = "android", not(feature = "revert-to-old-design")))]
pub fn install_tuner_web(library_root: &Path) {
    let dir = library_root.with_file_name("tuner-web");
    if let Err(error) = std::fs::create_dir_all(&dir) {
        log::warn!("could not create the tuner web directory: {error}");
        return;
    }
    for (name, bytes) in TUNER_WEB_FILES {
        let path = dir.join(name);
        let unchanged = std::fs::read(&path)
            .map(|existing| existing == *bytes)
            .unwrap_or(false);
        if unchanged {
            continue;
        }
        if let Err(error) = std::fs::write(&path, bytes) {
            log::warn!("could not write tuner web asset {name}: {error}");
            return;
        }
    }
    let _ = TUNER_WEB_DIR.set(dir);
}

/// Show, hide or move the tuner WebView to match the current egui screen.
///
/// Runs the Java call on the Android main thread, where the class loader can
/// find `TunerWeb` and where views may be created and changed.
#[cfg(all(target_os = "android", not(feature = "revert-to-old-design")))]
pub fn sync_tuner_web(visible: bool, top_px: i32, height_px: i32) {
    use jni::objects::JObject;
    use jni::refs::Global;
    use jni::{JValue, jni_sig, jni_str};

    let desired = if visible {
        (true, top_px.max(0), height_px.max(0))
    } else {
        (false, 0, 0)
    };
    let changed = {
        let mut last = TUNER_WEB_LAST
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *last == desired {
            false
        } else {
            *last = desired;
            true
        }
    };
    if !changed {
        return;
    }
    let Some(dir) = TUNER_WEB_DIR.get() else {
        return;
    };
    let dir = dir.to_string_lossy().into_owned();
    let Some(owned) = APP.get().cloned() else {
        return;
    };
    let handle = owned.clone();
    owned.run_on_java_main_thread(Box::new(move || {
        let vm_ptr = handle.vm_as_ptr() as usize;
        let activity_ptr = handle.activity_as_ptr() as usize;
        if vm_ptr == 0 || activity_ptr == 0 {
            return;
        }
        let outcome = std::panic::catch_unwind(|| -> Result<(), jni::errors::Error> {
            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
            vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
                let raw_activity = activity_ptr as jni::sys::jobject;
                // SAFETY: the activity pointer is valid while the app lives.
                let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
                if desired.0 {
                    let dir = env.new_string(&dir)?;
                    env.call_static_method(
                        jni_str!("com/chordairust/app/TunerWeb"),
                        jni_str!("show"),
                        jni_sig!("(Landroid/app/Activity;Ljava/lang/String;II)V"),
                        &[
                            JValue::Object(&*activity),
                            JValue::from(&dir),
                            JValue::Int(desired.1),
                            JValue::Int(desired.2),
                        ],
                    )?;
                } else {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/TunerWeb"),
                        jni_str!("hide"),
                        jni_sig!("(Landroid/app/Activity;)V"),
                        &[JValue::Object(&*activity)],
                    )?;
                }
                Ok(())
            })
        });
        if let Err(error) = outcome {
            log::warn!("could not update the tuner web view: {error:?}");
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn inbox_path_is_under_root() {
        assert_eq!(
            inbox_path(Path::new("/data/files")),
            Path::new("/data/files/inbox")
        );
        // ImportActivity's fallback must match this layout.
        assert_eq!(
            Path::new("/data/files/library").join("inbox"),
            Path::new("/data/files/library/inbox")
        );
    }
}
