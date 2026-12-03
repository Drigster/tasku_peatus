use std::{path::PathBuf, sync::LazyLock};

// pub fn get_or<T>(name: &str, default: Value) -> Value
// where
//     T: std::str::FromStr + Clone,
// {
//     let root = Builder::new().prefix("simple-db").tempdir().unwrap();
//     fs::create_dir_all(root.path()).unwrap();
//     let path = root.path();

//     let mut manager = Manager::<SafeModeEnvironment>::singleton().write().unwrap();
//     let created_arc = manager.get_or_create(path, Rkv::new::<SafeMode>).unwrap();
//     let env = created_arc.read().unwrap();

//     // Then you can use the environment handle to get a handle to a datastore:
//     let store = env.open_single("mydb", StoreOptions::create()).unwrap();

//     // Use a write transaction to mutate the store via a `Writer`. There can be only
//     // one writer for a given environment, so opening a second one will block until
//     // the first completes.
//     let mut writer = env.write().unwrap();

//     // Keys are `AsRef<[u8]>`, while values are `Value` enum instances. Use the `Blob`
//     // variant to store arbitrary collections of bytes. Putting data returns a
//     // `Result<(), StoreError>`, where StoreError is an enum identifying the reason
//     // for a failure.
//     store.put(&mut writer, "int", &Value::I64(1234)).unwrap();
//     store
//         .put(&mut writer, "uint", &Value::U64(1234_u64))
//         .unwrap();
//     store
//         .put(&mut writer, "float", &Value::F64(1234.0.into()))
//         .unwrap();
//     store
//         .put(&mut writer, "instant", &Value::Instant(1528318073700))
//         .unwrap();
//     store
//         .put(&mut writer, "boolean", &Value::Bool(true))
//         .unwrap();
//     store
//         .put(&mut writer, "string", &Value::Str("Héllo, wörld!"))
//         .unwrap();
//     store
//         .put(
//             &mut writer,
//             "json",
//             &Value::Json(r#"{"foo":"bar", "number": 1}"#),
//         )
//         .unwrap();
//     store
//         .put(&mut writer, "blob", &Value::Blob(b"blob"))
//         .unwrap();

//     // You must commit a write transaction before the writer goes out of scope, or the
//     // transaction will abort and the data won't persist.
//     writer.commit().unwrap();
// }

pub fn get_cache_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    #[cfg(not(target_os = "android"))]
    {
        let path = dirs::cache_dir().unwrap();
        Ok(path)
    }
    #[cfg(target_os = "android")]
    {
        use crate::utils::jni_utils::get_cache_dir_android;
        get_cache_dir_android()
    }
}

/// The app's cache directory, resolved and created once.
///
/// The four cache-path helpers each used to call `get_cache_dir()` (a `dirs`
/// lookup, or a JNI call on Android), stat the directory and possibly create it
/// — on every call, several times per fetch.
static APP_CACHE_DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    let cache_dir = get_cache_dir()
        .expect("Could not resolve cache directory")
        .join(crate::launch_config::APP_DIR_NAME);

    if !cache_dir.exists() {
        std::fs::create_dir_all(&cache_dir).expect("Could not create cache directory");
    }

    cache_dir
});

pub fn app_cache_dir() -> &'static PathBuf {
    &APP_CACHE_DIR
}

/// Where the app keeps what the user made, like favourites: unlike the cache,
/// Android and cleanup tools leave it alone.
fn get_data_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    #[cfg(not(target_os = "android"))]
    {
        dirs::data_dir().ok_or_else(|| "no data directory".into())
    }
    #[cfg(target_os = "android")]
    {
        crate::utils::jni_utils::get_files_dir_android()
    }
}

/// The app's data directory, resolved and created once.
static APP_DATA_DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    let data_dir = get_data_dir()
        .expect("Could not resolve data directory")
        .join(crate::launch_config::APP_DIR_NAME);
    if !data_dir.exists() {
        std::fs::create_dir_all(&data_dir).expect("Could not create data directory");
    }
    data_dir
});

pub fn app_data_dir() -> &'static PathBuf {
    &APP_DATA_DIR
}
