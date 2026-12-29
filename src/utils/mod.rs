pub mod changelog;
pub mod favourites;
#[cfg(feature = "geoclue")]
pub mod geoclue;
#[cfg(target_os = "android")]
pub mod jni_utils;
pub mod language;
pub mod log_file;
pub mod notices;
pub mod permissions;
pub mod preferences;
pub mod search;
pub mod settings;
pub mod text_utils;
pub mod transit;
#[cfg(feature = "self-update")]
pub mod update;

/// Opens a web page in the browser.
pub fn open_url(url: &str) {
    #[cfg(target_os = "android")]
    {
        if let Err(e) = jni_utils::open_url_android(url) {
            log::error!("Could not open {url}: {e}");
        }
    }
    #[cfg(not(target_os = "android"))]
    freya::prelude::Platform::get().open_url(url);
}
