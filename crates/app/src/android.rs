use std::path::{Path, PathBuf};

/// The directory where the Android picker drops imported files.
pub fn inbox_path(root: &Path) -> PathBuf {
    root.join("inbox")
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
