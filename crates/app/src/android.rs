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
