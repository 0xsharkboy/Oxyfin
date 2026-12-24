//! What Oxyfin asks of Android itself. Call [`init`] before anything else.

mod authorities;

#[cfg(feature = "mpv")]
use std::ffi::{c_int, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;

use android_activity::{AndroidApp, WindowManagerFlags};
use jni::errors::Result as JniResult;
use jni::objects::{JObject, JString};
use jni::refs::Global;
use jni::{Env, JavaVM, jni_sig, jni_str};

pub use authorities::trusted_authorities;

static APP: OnceLock<AndroidApp> = OnceLock::new();

/// Why Android refused something.
#[derive(Debug, thiserror::Error)]
pub enum AndroidError {
    /// [`init`] was not called.
    #[error("the Android activity is not known yet")]
    NotInitialized,
    /// A Java call failed.
    #[error("Java call failed: {0}")]
    Java(#[from] jni::errors::Error),
    /// FFmpeg did not take the Java virtual machine.
    #[error("FFmpeg refused the Java virtual machine ({0})")]
    Ffmpeg(i32),
}

#[cfg(feature = "mpv")]
#[link(name = "avcodec")]
unsafe extern "C" {
    fn av_jni_set_java_vm(vm: *mut c_void, log_ctx: *mut c_void) -> c_int;
}

/// Keeps `app` for the other functions, and lets FFmpeg reach MediaCodec.
pub fn init(app: &AndroidApp) -> Result<(), AndroidError> {
    let _ = APP.set(app.clone());
    #[cfg(feature = "mpv")]
    {
        // SAFETY: the Java virtual machine lives as long as the process.
        let code = unsafe { av_jni_set_java_vm(app.vm_as_ptr().cast(), std::ptr::null_mut()) };
        if code < 0 {
            return Err(AndroidError::Ffmpeg(code));
        }
    }
    Ok(())
}

/// Runs `call` with the activity. A Java exception it leaves is cleared and returned as an error.
fn with_activity<T>(
    app: &AndroidApp,
    call: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> JniResult<T>,
) -> Result<T, AndroidError> {
    let raw = app.activity_as_ptr() as jni::sys::jobject;
    Ok(JavaVM::singleton()?.attach_current_thread(|env| {
        // SAFETY: a global reference to the activity, valid while `app` is.
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        call(env, activity.as_ref())
    })?)
}

fn activity() -> Result<&'static AndroidApp, AndroidError> {
    APP.get().ok_or(AndroidError::NotInitialized)
}

/// The text of `object`, a Java string.
fn text(env: &Env<'_>, object: JObject<'_>) -> JniResult<String> {
    env.cast_local::<JString>(object)?.try_to_string(env)
}

/// The value `result` holds, or `None` with a warning.
fn logged<T>(what: &str, result: Result<T, AndroidError>) -> Option<T> {
    result
        .inspect_err(|error| log::warn!("cannot {what}: {error}"))
        .ok()
}

/// The model of the device, such as "Pixel 9".
pub fn device_model() -> Option<String> {
    let model = activity().and_then(|app| {
        with_activity(app, |env, _| {
            let model = env
                .get_static_field(
                    jni_str!("android/os/Build"),
                    jni_str!("MODEL"),
                    jni_sig!("Ljava/lang/String;"),
                )?
                .l()?;
            text(env, model)
        })
    });
    logged("read the device model", model)
}

/// The directory of the app that Android may empty when it needs room.
pub fn cache_dir() -> Option<PathBuf> {
    let dir = activity().and_then(|app| {
        with_activity(app, |env, activity| {
            let dir = env
                .call_method(
                    activity,
                    jni_str!("getCacheDir"),
                    jni_sig!("()Ljava/io/File;"),
                    &[],
                )?
                .l()?;
            let path = env
                .call_method(
                    &dir,
                    jni_str!("getAbsolutePath"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            text(env, path)
        })
    });
    logged("find the cache directory", dir).map(PathBuf::from)
}

/// Keeps the screen on while the app shows, or lets it sleep again.
pub fn keep_screen_on(on: bool) {
    let Some(app) = logged("keep the screen on", activity()) else {
        return;
    };
    let flag = WindowManagerFlags::KEEP_SCREEN_ON;
    let none = WindowManagerFlags::empty();
    if on {
        app.set_window_flags(flag, none);
    } else {
        app.set_window_flags(none, flag);
    }
}

/// Puts the app in the background, as the Home button does.
pub fn leave() {
    let Some(app) = logged("leave the app", activity()) else {
        return;
    };
    app.run_on_java_main_thread(Box::new(move || {
        let moved = with_activity(app, |env, activity| {
            env.call_method(
                activity,
                jni_str!("moveTaskToBack"),
                jni_sig!("(Z)Z"),
                &[true.into()],
            )?
            .z()
        });
        if logged("leave the app", moved) == Some(false) {
            log::warn!("Android kept the app in front");
        }
    }));
}
