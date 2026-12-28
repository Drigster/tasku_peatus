use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;

const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/Drigster/tasku_peatus/releases/latest";
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long downloading an APK may take in all. Generous, as it is tens of
/// megabytes and the phone may be on a slow connection.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const USER_AGENT: &str = concat!("tasku_peatus/", env!("CARGO_PKG_VERSION"));
/// Where downloaded APKs are kept, inside the app's cache directory.
const DOWNLOAD_DIR: &str = "updates";

/// A published release that is newer than the running app.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    /// The APK attached to the release, if there is one.
    pub apk: Option<Apk>,
}

/// An APK attached to a release.
#[derive(Debug, Clone, PartialEq)]
pub struct Apk {
    pub url: String,
    /// In bytes, as GitHub reports it.
    pub size: u64,
}

#[derive(Deserialize)]
struct LatestRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

/// Asks GitHub for the latest release. Returns it only when it is newer than
/// this build.
pub fn latest_release() -> Result<Option<Release>, String> {
    let body = ureq::get(LATEST_RELEASE_URL)
        .config()
        .timeout_global(Some(TIMEOUT))
        .build()
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    newer_release(env!("CARGO_PKG_VERSION"), &body)
}

/// Opens the release page in the browser.
pub fn open_release_page(url: &str) {
    super::open_url(url);
}

/// Whether this build installs updates itself, instead of sending the user to
/// the release page.
pub const fn installs_updates() -> bool {
    cfg!(target_os = "android")
}

/// Downloads `apk` of `version` to the app's cache, reporting the bytes
/// received so far and the total as it goes. Earlier downloads are deleted
/// first. Returns where the APK was saved.
pub fn download_apk(
    apk: &Apk,
    version: &str,
    on_progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let dir = super::preferences::app_cache_dir().join(DOWNLOAD_DIR);
    // Only the newest download is ever needed.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let path = dir.join(format!("tasku_peatus-{version}.apk"));
    let partial = path.with_extension("apk.part");

    let mut response = ureq::get(&apk.url)
        .config()
        .timeout_connect(Some(TIMEOUT))
        .timeout_recv_response(Some(TIMEOUT))
        .timeout_recv_body(Some(DOWNLOAD_TIMEOUT))
        .build()
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| e.to_string())?;
    let mut reader = response.body_mut().with_config().limit(apk.size).reader();
    let mut file = fs::File::create(&partial).map_err(|e| e.to_string())?;
    let copied = copy_with_progress(&mut reader, &mut file, apk.size, on_progress)
        .and_then(|()| file.sync_all().map_err(|e| e.to_string()));
    if let Err(e) = copied {
        let _ = fs::remove_file(&partial);
        return Err(e);
    }
    fs::rename(&partial, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Hands a downloaded APK to Android's package installer, which asks the user
/// to confirm. What happens next comes back through [`install_events`].
#[cfg(target_os = "android")]
pub fn install_apk(path: &Path) -> Result<(), String> {
    super::jni_utils::install_apk(path).map_err(|e| e.to_string())
}

/// Only Android installs updates; see [`installs_updates`].
#[cfg(not(target_os = "android"))]
pub fn install_apk(_path: &Path) -> Result<(), String> {
    Err("this platform doesn't install updates".into())
}

#[cfg(target_os = "android")]
pub use super::jni_utils::{InstallEvent, install_events};

/// Copies `reader` to `writer`, calling `on_progress` with the bytes copied so
/// far and `total`. Fails if the copy doesn't come to exactly `total` bytes, as
/// when the connection drops partway.
fn copy_with_progress(
    reader: &mut impl Read,
    writer: &mut impl Write,
    total: u64,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let mut buffer = vec![0; 64 * 1024];
    let mut copied = 0;
    on_progress(copied, total);
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        };
        writer
            .write_all(&buffer[..read])
            .map_err(|e| e.to_string())?;
        copied += read as u64;
        on_progress(copied, total);
    }
    if copied != total {
        return Err(format!("downloaded {copied} of {total} bytes"));
    }
    Ok(())
}

/// The release in a GitHub `releases/latest` response, if it is newer than
/// `current`.
fn newer_release(current: &str, body: &str) -> Result<Option<Release>, String> {
    let latest: LatestRelease = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if !is_newer(current, &latest.tag_name) {
        return Ok(None);
    }
    let apk = latest
        .assets
        .into_iter()
        .find(|asset| asset.name.ends_with(".apk"))
        .map(|asset| Apk {
            url: asset.browser_download_url,
            size: asset.size,
        });
    Ok(Some(Release {
        version: latest.tag_name.trim_start_matches('v').to_string(),
        url: latest.html_url,
        apk,
    }))
}

/// Whether `latest` is a later `MAJOR.MINOR.PATCH` version than `current`.
/// Either may have a leading `v`. Anything else is never newer.
fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_version(current), parse_version(latest)) {
        (Some(current), Some(latest)) => latest > current,
        _ => false,
    }
}

fn parse_version(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.trim_start_matches('v').split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        *number = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_numerically() {
        assert!(is_newer("0.7.0", "v0.7.1"));
        assert!(is_newer("0.7.9", "0.8.0"));
        assert!(is_newer("0.9.0", "1.0.0"));
        assert!(is_newer("0.7.0", "0.10.0"));
        assert!(!is_newer("0.7.0", "v0.7.0"));
        assert!(!is_newer("0.7.1", "0.7.0"));
    }

    #[test]
    fn ignores_tags_that_are_not_versions() {
        assert!(!is_newer("0.7.0", "nightly"));
        assert!(!is_newer("0.7.0", "v0.8"));
        assert!(!is_newer("0.7.0", "v0.8.0.1"));
    }

    #[test]
    fn reads_the_latest_release() {
        let body = r#"{"tag_name":"v0.8.0","html_url":"https://github.com/Drigster/tasku_peatus/releases/tag/v0.8.0","name":"x"}"#;
        assert_eq!(
            newer_release("0.7.0", body),
            Ok(Some(Release {
                version: "0.8.0".into(),
                url: "https://github.com/Drigster/tasku_peatus/releases/tag/v0.8.0".into(),
                apk: None,
            }))
        );
        assert_eq!(newer_release("0.8.0", body), Ok(None));
    }

    #[test]
    fn finds_the_apk_among_the_assets() {
        let body = r#"{
            "tag_name": "v0.9.0",
            "html_url": "https://github.com/Drigster/tasku_peatus/releases/tag/v0.9.0",
            "assets": [
                {"name": "notes.txt", "size": 10, "browser_download_url": "https://example.com/notes.txt"},
                {"name": "tasku_peatus-0.9.0.apk", "size": 30220455, "browser_download_url": "https://example.com/tasku_peatus-0.9.0.apk"}
            ]
        }"#;
        let release = newer_release("0.8.1", body).unwrap().unwrap();
        assert_eq!(
            release.apk,
            Some(Apk {
                url: "https://example.com/tasku_peatus-0.9.0.apk".into(),
                size: 30220455,
            })
        );
    }

    #[test]
    fn rejects_responses_without_a_release() {
        assert!(newer_release("0.7.0", r#"{"message":"Not Found"}"#).is_err());
    }

    #[test]
    fn copies_and_reports_progress() {
        let data = vec![7u8; 200 * 1024];
        let mut copied = Vec::new();
        let mut reports = Vec::new();
        copy_with_progress(
            &mut data.as_slice(),
            &mut copied,
            data.len() as u64,
            |done, total| reports.push((done, total)),
        )
        .unwrap();
        assert_eq!(copied, data);
        assert_eq!(reports.first(), Some(&(0, data.len() as u64)));
        assert_eq!(
            reports.last(),
            Some(&(data.len() as u64, data.len() as u64))
        );
        assert!(reports.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn fails_when_the_download_is_cut_short() {
        let data = vec![7u8; 1000];
        let result = copy_with_progress(&mut data.as_slice(), &mut Vec::new(), 2000, |_, _| {});
        assert_eq!(result, Err("downloaded 1000 of 2000 bytes".into()));
    }
}
