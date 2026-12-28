use blocking::unblock;
use std::collections::HashMap;

use jni::{
    Env, EnvUnowned, JavaVM, jni_sig, jni_str,
    objects::{JClass, JFloatArray, JObject, JString, JValue},
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{LazyLock, Mutex};

type LocationUpdatesCallback = Box<dyn Fn((f64, f64, f32)) + Send + Sync>;
type LocationEnabledCallback = Box<dyn Fn(bool) + Send + Sync>;

static PERMISSION_REQUEST_ID: AtomicI64 = AtomicI64::new(1);
static PERMISSION_REQUESTS: LazyLock<Mutex<HashMap<i64, std::sync::mpsc::Sender<bool>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Attaches the current thread to the JVM and runs `f` with the Android
/// `Context`. A pending Java exception is cleared when `f` fails, so the next
/// JNI call on this thread doesn't abort.
fn with_android_env<T>(
    f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>,
) -> Result<T, Box<dyn std::error::Error>> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };

    vm.attach_current_thread(|env| {
        let context = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        let result = f(env, &context);
        if result.is_err() && env.exception_check() {
            env.exception_describe();
            env.exception_clear();
        }
        result
    })
    .map_err(Into::into)
}

/// App classes aren't visible to `FindClass` from a native thread, so they are
/// loaded through the context's class loader.
fn load_app_class<'local>(
    env: &mut Env<'local>,
    context: &JObject,
    name: &str,
) -> jni::errors::Result<JClass<'local>> {
    let class_loader = env
        .call_method(
            context,
            jni_str!("getClassLoader"),
            jni_sig!("()Ljava/lang/ClassLoader;"),
            &[],
        )?
        .l()?;
    let class_name = env.new_string(name)?;
    let class = env
        .call_method(
            &class_loader,
            jni_str!("loadClass"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[JValue::Object(&class_name)],
        )?
        .l()?;
    env.cast_local::<JClass>(class)
}

/// Calls a `static void method(Context, long)` on one of the app's helper classes.
fn call_helper(
    class_name: &str,
    method: &'static jni::strings::JNIStr,
    arg: i64,
) -> Result<(), Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(env, context, class_name)?;
        env.call_static_method(
            &class,
            method,
            jni_sig!("(Landroid/content/Context;J)V"),
            &[JValue::Object(context), JValue::Long(arg)],
        )?;
        Ok(())
    })
}

pub fn get_cache_dir_android() -> Result<PathBuf, Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(
            env,
            context,
            "dev.drigster.taskupeatus.AndroidStorageHelper",
        )?;
        let path = env
            .call_static_method(
                &class,
                jni_str!("getCacheDir"),
                jni_sig!("(Landroid/content/Context;)Ljava/lang/String;"),
                &[JValue::Object(context)],
            )?
            .l()?;
        let path = env.cast_local::<JString>(path)?;
        let path: String = path.mutf8_chars(env)?.into();
        Ok(PathBuf::from(path))
    })
}

/// The app's private files directory, which Android keeps when it clears
/// caches.
pub fn get_files_dir_android() -> Result<PathBuf, Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(
            env,
            context,
            "dev.drigster.taskupeatus.AndroidStorageHelper",
        )?;
        let path = env
            .call_static_method(
                &class,
                jni_str!("getFilesDir"),
                jni_sig!("(Landroid/content/Context;)Ljava/lang/String;"),
                &[JValue::Object(context)],
            )?
            .l()?;
        let path = env.cast_local::<JString>(path)?;
        let path: String = path.mutf8_chars(env)?.into();
        Ok(PathBuf::from(path))
    })
}

pub fn open_url_android(url: &str) -> Result<(), Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(env, context, "dev.drigster.taskupeatus.AndroidUiHelper")?;
        let url = env.new_string(url)?;
        env.call_static_method(
            &class,
            jni_str!("openUrl"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(context), JValue::Object(&url)],
        )?;
        Ok(())
    })
}

/// The code of the phone's language, such as "et".
pub fn get_language_android() -> Result<String, Box<dyn std::error::Error>> {
    with_android_env(|env, _| {
        let locale = env
            .call_static_method(
                jni_str!("java/util/Locale"),
                jni_str!("getDefault"),
                jni_sig!("()Ljava/util/Locale;"),
                &[],
            )?
            .l()?;
        let language = env
            .call_method(
                &locale,
                jni_str!("getLanguage"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let language = env.cast_local::<JString>(language)?;
        Ok(language.mutf8_chars(env)?.into())
    })
}

/// Puts the app in the background.
pub fn leave_app_android() -> Result<(), Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(env, context, "dev.drigster.taskupeatus.AndroidUiHelper")?;
        env.call_static_method(
            &class,
            jni_str!("leaveApp"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(context)],
        )?;
        Ok(())
    })
}

pub fn get_bar_sizes() -> Result<(f32, f32, f32, f32), Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(env, context, "dev.drigster.taskupeatus.AndroidUiHelper")?;
        let insets = env
            .call_static_method(
                &class,
                jni_str!("getBarSizes"),
                jni_sig!("(Landroid/content/Context;)[F"),
                &[JValue::Object(context)],
            )?
            .l()?;

        if insets.is_null() {
            return Ok((0.0, 0.0, 0.0, 0.0));
        }

        let insets = env.cast_local::<JFloatArray>(insets)?;
        if insets.len(env)? < 4 {
            return Ok((0.0, 0.0, 0.0, 0.0));
        }

        let mut values = [0.0_f32; 4];
        insets.get_region(env, 0, &mut values)?;
        Ok((values[0], values[1], values[2], values[3]))
    })
}

pub async fn check_and_request_permissions() -> Result<bool, Box<dyn std::error::Error>> {
    let request_id = PERMISSION_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = std::sync::mpsc::channel::<bool>();

    PERMISSION_REQUESTS
        .lock()
        .map_err(|_| "Permission requests lock poisoned")?
        .insert(request_id, tx);

    if let Err(err) = call_helper(
        "dev.drigster.taskupeatus.RustPermissionHelper",
        jni_str!("requestLocationPermission"),
        request_id,
    ) {
        if let Ok(mut requests) = PERMISSION_REQUESTS.lock() {
            requests.remove(&request_id);
        }
        return Err(err);
    }

    let permission_result =
        unblock(
            move || match rx.recv_timeout(std::time::Duration::from_secs(30)) {
                Ok(granted) => granted,
                Err(_) => {
                    if let Ok(mut requests) = PERMISSION_REQUESTS.lock() {
                        requests.remove(&request_id);
                    }
                    false
                }
            },
        )
        .await;

    Ok(permission_result)
}

pub fn start_location_enabled_updates<F>(callback: F) -> Result<i64, Box<dyn std::error::Error>>
where
    F: Fn(bool) + Send + Sync + 'static,
{
    let callback_box: Box<LocationEnabledCallback> = Box::new(Box::new(callback));
    let callback_ptr = Box::into_raw(callback_box) as i64;

    if let Err(err) = call_helper(
        "dev.drigster.taskupeatus.RustLocationHelper",
        jni_str!("startLocationEnabledUpdates"),
        callback_ptr,
    ) {
        unsafe {
            drop(Box::from_raw(callback_ptr as *mut LocationEnabledCallback));
        }
        return Err(err);
    }

    Ok(callback_ptr)
}

// pub fn stop_location_enabled_updates(callback_ptr: i64) -> Result<(), Box<dyn std::error::Error>> {
//     call_helper(
//         "dev.drigster.taskupeatus.RustLocationHelper",
//         jni_str!("stopLocationEnabledUpdates"),
//         callback_ptr,
//     )?;
//     unsafe {
//         drop(Box::from_raw(callback_ptr as *mut LocationEnabledCallback));
//     }
//     Ok(())
// }

pub fn start_location_updates<F>(callback: F) -> Result<i64, Box<dyn std::error::Error>>
where
    F: Fn((f64, f64, f32)) + Send + Sync + 'static,
{
    let callback_box: Box<LocationUpdatesCallback> = Box::new(Box::new(callback));
    let callback_ptr = Box::into_raw(callback_box) as i64;

    if let Err(err) = call_helper(
        "dev.drigster.taskupeatus.RustLocationHelper",
        jni_str!("startLocationUpdates"),
        callback_ptr,
    ) {
        unsafe {
            drop(Box::from_raw(callback_ptr as *mut LocationUpdatesCallback));
        }
        return Err(err);
    }

    Ok(callback_ptr)
}

// pub fn stop_location_updates(callback_ptr: i64) -> Result<(), Box<dyn std::error::Error>> {
//     call_helper(
//         "dev.drigster.taskupeatus.RustLocationHelper",
//         jni_str!("stopLocationUpdates"),
//         callback_ptr,
//     )?;
//     unsafe {
//         drop(Box::from_raw(callback_ptr as *mut LocationUpdatesCallback));
//     }
//     Ok(())
// }

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_drigster_taskupeatus_RustLocationHelper_onLocationChanged(
    _env: EnvUnowned,
    _class: JClass,
    callback_ptr: i64,
    lat: f64,
    lng: f64,
    accuracy: f32,
) {
    unsafe {
        let callback = &*(callback_ptr as *const LocationUpdatesCallback);
        callback((lat, lng, accuracy));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_drigster_taskupeatus_RustPermissionHelper_onPermissionResult(
    _env: EnvUnowned,
    _class: JClass,
    callback_ptr: i64,
    granted: bool,
) {
    if let Ok(mut requests) = PERMISSION_REQUESTS.lock()
        && let Some(sender) = requests.remove(&callback_ptr)
    {
        let _ = sender.send(granted);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_drigster_taskupeatus_RustLocationHelper_onLocationEnabledChanged(
    _env: EnvUnowned,
    _class: JClass,
    callback_ptr: i64,
    enabled: bool,
) {
    unsafe {
        let callback = &*(callback_ptr as *const LocationEnabledCallback);
        callback(enabled);
    }
}

/// What happens to an update install handed to Android. A successful one
/// replaces the app, so it has no event.
#[cfg(feature = "self-update")]
#[derive(Debug, Clone, PartialEq)]
pub enum InstallEvent {
    /// The user confirmed, and Android is installing it.
    Installing,
    /// The user closed Android's install prompt.
    Cancelled,
    /// Android refused the APK, with its reason.
    Failed(String),
}

/// Where the install callbacks below send events. Replaced by every call to
/// [`install_events`].
#[cfg(feature = "self-update")]
static INSTALL_EVENTS: Mutex<Option<futures_channel::mpsc::UnboundedSender<InstallEvent>>> =
    Mutex::new(None);

/// Events of the installs handed to Android from now on. Only the latest
/// receiver gets them.
#[cfg(feature = "self-update")]
pub fn install_events() -> futures_channel::mpsc::UnboundedReceiver<InstallEvent> {
    let (tx, rx) = futures_channel::mpsc::unbounded();
    if let Ok(mut events) = INSTALL_EVENTS.lock() {
        *events = Some(tx);
    }
    rx
}

/// Hands the APK at `path` to Android's package installer. Android then asks
/// the user to confirm, and first to allow installs from this app if they
/// haven't yet.
#[cfg(feature = "self-update")]
pub fn install_apk(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let path = path.to_str().ok_or("the APK's path isn't valid UTF-8")?;
    with_android_env(|env, context| {
        let class = load_app_class(env, context, "dev.drigster.taskupeatus.AppUpdateHelper")?;
        let path = env.new_string(path)?;
        env.call_static_method(
            &class,
            jni_str!("installApk"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(context), JValue::Object(&path)],
        )?;
        Ok(())
    })
}

/// Android's `PackageInstaller.STATUS_FAILURE_ABORTED`: the user cancelled.
#[cfg(feature = "self-update")]
const STATUS_FAILURE_ABORTED: i32 = 3;

#[cfg(feature = "self-update")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_drigster_taskupeatus_AppUpdateHelper_onInstallStatus<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    status: i32,
    message: JString<'local>,
) {
    let message = match env
        .with_env(|env| -> jni::errors::Result<String> {
            if message.is_null() {
                Ok(String::new())
            } else {
                message.try_to_string(env)
            }
        })
        .into_outcome()
    {
        jni::Outcome::Ok(message) => message,
        _ => String::new(),
    };
    let result = if status == STATUS_FAILURE_ABORTED {
        log::info!("The update install was cancelled");
        InstallEvent::Cancelled
    } else {
        log::warn!("The update install failed with status {status}: {message}");
        InstallEvent::Failed(message)
    };
    send_install_event(result);
}

/// The share of a session's progress Android gives to the app writing the APK.
/// The rest is the install itself, which only starts once the user confirms.
#[cfg(feature = "self-update")]
const WRITING_SHARE: f32 = 0.8;

#[cfg(feature = "self-update")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_drigster_taskupeatus_AppUpdateHelper_onInstallSessionEvent(
    _env: EnvUnowned,
    _class: JClass,
    active: bool,
    progress: f32,
) {
    log::debug!("Update install session: active {active}, progress {progress:.3}");
    if progress > WRITING_SHARE + 0.001 {
        send_install_event(InstallEvent::Installing);
    }
}

#[cfg(feature = "self-update")]
fn send_install_event(event: InstallEvent) {
    if let Ok(events) = INSTALL_EVENTS.lock()
        && let Some(events) = events.as_ref()
    {
        let _ = events.unbounded_send(event);
    }
}

/// Whether the user has allowed the app to install updates.
#[cfg(feature = "self-update")]
pub fn can_install_updates() -> Result<bool, Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(env, context, "dev.drigster.taskupeatus.AppUpdateHelper")?;
        env.call_static_method(
            &class,
            jni_str!("canInstallUpdates"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(context)],
        )?
        .z()
    })
}

/// Opens Android's screen where the user allows the app to install updates.
#[cfg(feature = "self-update")]
pub fn open_install_permission_settings() -> Result<(), Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(env, context, "dev.drigster.taskupeatus.AppUpdateHelper")?;
        env.call_static_method(
            &class,
            jni_str!("openInstallPermissionSettings"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(context)],
        )?;
        Ok(())
    })
}

/// 2 if precise location is allowed, 1 if only approximate, 0 if neither.
pub fn location_permission() -> Result<i32, Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(
            env,
            context,
            "dev.drigster.taskupeatus.RustPermissionHelper",
        )?;
        env.call_static_method(
            &class,
            jni_str!("locationPermission"),
            jni_sig!("(Landroid/content/Context;)I"),
            &[JValue::Object(context)],
        )?
        .i()
    })
}

/// Opens the app's page in Android's settings, which lists its permissions.
pub fn open_app_settings() -> Result<(), Box<dyn std::error::Error>> {
    with_android_env(|env, context| {
        let class = load_app_class(
            env,
            context,
            "dev.drigster.taskupeatus.RustPermissionHelper",
        )?;
        env.call_static_method(
            &class,
            jni_str!("openAppSettings"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(context)],
        )?;
        Ok(())
    })
}
