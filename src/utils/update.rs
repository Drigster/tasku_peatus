use std::time::Duration;

use freya::prelude::Platform;
use serde::Deserialize;

const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/Drigster/tasku_peatus/releases/latest";
const TIMEOUT: Duration = Duration::from_secs(10);

/// A published release that is newer than the running app.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

#[derive(Deserialize)]
struct LatestRelease {
    tag_name: String,
    html_url: String,
}

/// Asks GitHub for the latest release. Returns it only when it is newer than
/// this build.
pub fn latest_release() -> Result<Option<Release>, String> {
    let body = ureq::get(LATEST_RELEASE_URL)
        .config()
        .timeout_global(Some(TIMEOUT))
        .build()
        .header(
            "User-Agent",
            concat!("tasku_peatus/", env!("CARGO_PKG_VERSION")),
        )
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
    #[cfg(target_os = "android")]
    {
        if let Err(e) = crate::utils::jni_utils::open_url_android(url) {
            log::error!("Could not open {url}: {e}");
        }
    }
    #[cfg(not(target_os = "android"))]
    Platform::get().open_url(url);
}

/// The release in a GitHub `releases/latest` response, if it is newer than
/// `current`.
fn newer_release(current: &str, body: &str) -> Result<Option<Release>, String> {
    let latest: LatestRelease = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if !is_newer(current, &latest.tag_name) {
        return Ok(None);
    }
    Ok(Some(Release {
        version: latest.tag_name.trim_start_matches('v').to_string(),
        url: latest.html_url,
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
            }))
        );
        assert_eq!(newer_release("0.8.0", body), Ok(None));
    }

    #[test]
    fn rejects_responses_without_a_release() {
        assert!(newer_release("0.7.0", r#"{"message":"Not Found"}"#).is_err());
    }
}
