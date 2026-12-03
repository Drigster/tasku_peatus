//! Loads a timetable file (stops or routes) from the server or the local cache.
//!
//! The server is always asked first whether it has a newer copy, so the app
//! shows the most recent data it can get. The cache is used without a download
//! only when it is at least as new as the server's copy. When the server cannot
//! be reached, or the download fails, the cache is the newest data available
//! and is used instead.

use std::{error::Error, fs, path::Path};

use chrono::{DateTime, Utc};
use revision::{DeserializeRevisioned, SerializeRevisioned, from_slice, to_vec};

pub type LoadError = Box<dyn Error + Send + Sync>;

/// What the server said about its copy of a file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ServerVersion {
    /// The `Last-Modified` time of the server's copy.
    Modified(DateTime<Utc>),
    /// The server answered without a usable `Last-Modified` header.
    Unknown,
    /// The server could not be reached.
    Unreachable,
}

/// How to get the data, decided from the server's answer and the cache.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Plan {
    UseCache,
    /// Download, falling back to the cache if the download fails.
    Download,
}

/// Decides between the cache and a download. `cached_at` is when the cache was
/// written, or `None` when there is no cache.
pub fn plan(server: ServerVersion, cached_at: Option<DateTime<Utc>>) -> Plan {
    match (server, cached_at) {
        (ServerVersion::Modified(modified), Some(cached_at)) if cached_at >= modified => {
            Plan::UseCache
        }
        // Offline: the cache, if any, is the newest data there is. Without one
        // the download still runs, so the error says why nothing loaded.
        (ServerVersion::Unreachable, Some(_)) => Plan::UseCache,
        _ => Plan::Download,
    }
}

/// Asks the server for `url`'s `Last-Modified` time.
pub fn server_version(url: &str) -> ServerVersion {
    match ureq::head(url).call() {
        Ok(response) => response
            .headers()
            .get("Last-Modified")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| DateTime::parse_from_rfc2822(value).ok())
            .map_or(ServerVersion::Unknown, |modified| {
                ServerVersion::Modified(modified.to_utc())
            }),
        Err(e) => {
            log::warn!("Could not check {url} for updates: {e}");
            ServerVersion::Unreachable
        }
    }
}

/// When the cache at `stamp_path` was written, if there is a cache at all.
fn cached_at(data_path: &Path, stamp_path: &Path) -> Option<DateTime<Utc>> {
    if !data_path.exists() {
        return None;
    }
    // A missing or unreadable stamp still leaves a usable cache, just one of
    // unknown age, so it counts as older than anything on the server.
    let stamp = fs::read_to_string(stamp_path).ok();
    Some(
        stamp
            .and_then(|stamp| stamp.trim().parse::<i64>().ok())
            .and_then(|timestamp| DateTime::<Utc>::from_timestamp(timestamp, 0))
            .unwrap_or(DateTime::<Utc>::MIN_UTC),
    )
}

fn read_cache<T: DeserializeRevisioned>(data_path: &Path) -> Result<T, LoadError> {
    let bytes = fs::read(data_path)?;
    Ok(from_slice(&bytes)?)
}

fn write_cache<T: SerializeRevisioned>(
    data: &T,
    data_path: &Path,
    stamp_path: &Path,
) -> Result<(), LoadError> {
    fs::write(data_path, to_vec(data)?)?;
    fs::write(stamp_path, Utc::now().timestamp().to_string())?;
    Ok(())
}

/// Downloads `url` and turns its body into the cached form. The body has to
/// start with `header`: a captive portal or proxy can answer with a web page
/// instead, which the parsers are not built to survive.
fn download<T>(url: &str, header: &str, parse: impl FnOnce(String) -> T) -> Result<T, LoadError> {
    let body = ureq::get(url).call()?.body_mut().read_to_string()?;
    if !body.trim_start_matches('\u{feff}').starts_with(header) {
        return Err(format!("unexpected response from {url}").into());
    }
    Ok(parse(body))
}

/// Loads `name` (for log messages) from `url` or the cache, following [`plan`].
/// `header` is how the file's first line starts. Blocking: run it off the UI
/// thread.
pub fn load<T>(
    name: &str,
    url: &str,
    header: &str,
    data_path: &Path,
    stamp_path: &Path,
    parse: impl FnOnce(String) -> T,
) -> Result<T, LoadError>
where
    T: SerializeRevisioned + DeserializeRevisioned,
{
    let started = std::time::Instant::now();
    let server = server_version(url);
    log::info!(
        "{name}: server check took {} ms",
        started.elapsed().as_millis()
    );
    let cached_at = cached_at(data_path, stamp_path);
    log::debug!("{name}: server {server:?}, cache written {cached_at:?}");

    if plan(server, cached_at) == Plan::UseCache {
        let started = std::time::Instant::now();
        match read_cache(data_path) {
            Ok(data) => {
                log::info!(
                    "{name}: read the cache in {} ms",
                    started.elapsed().as_millis()
                );
                return Ok(data);
            }
            // A broken cache is no reason to give up; try the server.
            Err(e) => log::error!("Error reading cached {name}: {e}"),
        }
    }

    match download(url, header, parse) {
        Ok(data) => {
            // Failing to write the cache only costs a download next time.
            if let Err(e) = write_cache(&data, data_path, stamp_path) {
                log::error!("Error caching {name}: {e}");
            }
            Ok(data)
        }
        Err(e) if cached_at.is_some() => {
            log::warn!("Error downloading {name}, using the cache instead: {e}");
            read_cache(data_path)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(timestamp: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(timestamp, 0).unwrap()
    }

    #[test]
    fn a_cache_at_least_as_new_as_the_server_is_used() {
        let server = ServerVersion::Modified(at(100));
        assert_eq!(plan(server, Some(at(100))), Plan::UseCache);
        assert_eq!(plan(server, Some(at(200))), Plan::UseCache);
    }

    #[test]
    fn an_older_or_missing_cache_is_downloaded() {
        let server = ServerVersion::Modified(at(100));
        assert_eq!(plan(server, Some(at(99))), Plan::Download);
        assert_eq!(plan(server, None), Plan::Download);
    }

    #[test]
    fn without_a_last_modified_time_the_data_is_downloaded() {
        assert_eq!(plan(ServerVersion::Unknown, Some(at(100))), Plan::Download);
        assert_eq!(plan(ServerVersion::Unknown, None), Plan::Download);
    }

    #[test]
    fn offline_the_cache_is_used() {
        assert_eq!(
            plan(ServerVersion::Unreachable, Some(at(100))),
            Plan::UseCache
        );
        assert_eq!(
            plan(ServerVersion::Unreachable, Some(DateTime::<Utc>::MIN_UTC)),
            Plan::UseCache
        );
        assert_eq!(plan(ServerVersion::Unreachable, None), Plan::Download);
    }

    /// A port nothing listens on, so connecting fails at once.
    const UNREACHABLE: &str = "http://127.0.0.1:9/stops.txt";

    fn temp_paths(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "tasku_peatus_cache_test_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        (dir.join("data.dat"), dir.join("stamp.dat"))
    }

    #[test]
    fn offline_load_returns_the_cache() {
        let (data, stamp) = temp_paths("offline");
        write_cache(&vec![1u32, 2, 3], &data, &stamp).unwrap();

        let loaded: Vec<u32> = load("test", UNREACHABLE, "ID;", &data, &stamp, |_| vec![]).unwrap();
        assert_eq!(loaded, vec![1, 2, 3]);
    }

    #[test]
    fn offline_load_without_a_cache_is_an_error_not_a_panic() {
        let (data, stamp) = temp_paths("empty");
        let loaded = load::<Vec<u32>>("test", UNREACHABLE, "ID;", &data, &stamp, |_| vec![]);
        assert!(loaded.is_err());
    }

    #[test]
    fn a_cache_without_a_stamp_is_still_used_offline() {
        let (data, stamp) = temp_paths("nostamp");
        write_cache(&vec![7u32], &data, &stamp).unwrap();
        fs::remove_file(&stamp).unwrap();

        let loaded: Vec<u32> = load("test", UNREACHABLE, "ID;", &data, &stamp, |_| vec![]).unwrap();
        assert_eq!(loaded, vec![7]);
    }

    /// Serves `body` as an HTML page to every request, like a captive portal.
    fn portal(body: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/stops.txt", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        url
    }

    #[test]
    fn a_captive_portal_page_falls_back_to_the_cache() {
        let url = portal("<html>Log in to the Wi-Fi</html>");
        let (data, stamp) = temp_paths("portal");
        write_cache(&vec![4u32], &data, &stamp).unwrap();

        let loaded: Vec<u32> = load("test", &url, "ID;", &data, &stamp, |_| {
            panic!("a web page must not reach the parser")
        })
        .unwrap();
        assert_eq!(loaded, vec![4]);
    }

    #[test]
    fn a_captive_portal_page_without_a_cache_is_an_error() {
        let url = portal("<html>Log in to the Wi-Fi</html>");
        let (data, stamp) = temp_paths("portal_empty");
        let loaded = load::<Vec<u32>>("test", &url, "ID;", &data, &stamp, |_| vec![]);
        assert!(loaded.is_err());
    }

    #[test]
    fn a_feed_body_is_parsed_and_cached() {
        let url = portal("\u{feff}ID;SiriID;Lat");
        let (data, stamp) = temp_paths("feed");

        let loaded: Vec<u32> = load("test", &url, "ID;", &data, &stamp, |_| vec![9]).unwrap();
        assert_eq!(loaded, vec![9]);
        assert_eq!(read_cache::<Vec<u32>>(&data).unwrap(), vec![9]);
        assert!(cached_at(&data, &stamp).unwrap() > DateTime::<Utc>::MIN_UTC);
    }
}
