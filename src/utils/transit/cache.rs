//! Refreshes a timetable feed (stops or routes) in the local database from the
//! server.
//!
//! The server is always asked first whether it has a newer copy, so the app
//! shows the most recent data it can get. The database is used without a
//! download only when its copy is at least as new as the server's, going by the
//! date the server gave that copy. When it was downloaded says nothing: the
//! server can publish a file days after its date, or a proxy in front of it can
//! hand out an old copy. When the
//! server cannot be reached, or the download fails, the database already holds
//! the newest data available and is used as it is.

use std::{
    error::Error,
    fs,
    path::Path,
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, ErrorCode};

use crate::utils::{
    http,
    transit::db::{self, Feed},
};

/// How long the server gets to say whether it has a newer copy. After that the
/// saved copy is used.
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a download may stand still. Not a limit on the whole download,
/// which can be slow on a bad connection.
const STALL_TIMEOUT: Duration = Duration::from_secs(20);

pub type LoadError = Box<dyn Error + Send + Sync>;

/// What the server said about its copy of a file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ServerVersion {
    /// The `Last-Modified` time of the server's copy.
    Modified(DateTime<Utc>),
    /// The server answered without a usable `Last-Modified` header.
    Unknown,
    /// The server answered with an error, such as a bot check's 403.
    Refused,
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

/// Decides between the cache and a download. `has_cache` is whether there is a
/// cache, and `cached` the server's `Last-Modified` time of the copy in it, if
/// known.
pub fn plan(server: ServerVersion, has_cache: bool, cached: Option<DateTime<Utc>>) -> Plan {
    match (server, cached) {
        (ServerVersion::Modified(modified), Some(cached)) if has_cache && cached >= modified => {
            Plan::UseCache
        }
        // Offline or refused: the cache, if any, is the newest data there is.
        // Without one the download still runs, so the error says why nothing loaded.
        (ServerVersion::Unreachable | ServerVersion::Refused, _) if has_cache => Plan::UseCache,
        _ => Plan::Download,
    }
}

/// The `Last-Modified` time of a response, if it has a usable one.
fn last_modified<B>(response: &ureq::http::Response<B>) -> Option<DateTime<Utc>> {
    let value = response.headers().get("Last-Modified")?.to_str().ok()?;
    Some(DateTime::parse_from_rfc2822(value).ok()?.to_utc())
}

/// Asks the server for `url`'s `Last-Modified` time.
pub fn server_version(url: &str) -> ServerVersion {
    let response = http::head(url)
        .config()
        .timeout_global(Some(CHECK_TIMEOUT))
        .build()
        .call();
    match response {
        Ok(response) => {
            last_modified(&response).map_or(ServerVersion::Unknown, ServerVersion::Modified)
        }
        Err(e) => {
            log::warn!("Could not check {url} for updates: {e}");
            match e {
                ureq::Error::StatusCode(_) => ServerVersion::Refused,
                _ => ServerVersion::Unreachable,
            }
        }
    }
}

/// Opens the database, starting over with an empty one if the file is not a
/// usable database: it only holds downloaded data, which a refresh restores.
pub fn open_db(path: &Path) -> Result<Connection, LoadError> {
    match db::open(path) {
        Ok(conn) => Ok(conn),
        Err(rusqlite::Error::SqliteFailure(error, _))
            if matches!(
                error.code,
                ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase
            ) =>
        {
            log::error!("Timetable database is unusable ({error}), starting over");
            for suffix in ["", "-wal", "-shm"] {
                let mut file = path.as_os_str().to_owned();
                file.push(suffix);
                let _ = fs::remove_file(file);
            }
            Ok(db::open(path)?)
        }
        Err(e) => Err(e.into()),
    }
}

/// Downloads `url`. The body has to start with `header`: a captive portal or
/// proxy can answer with a web page instead, which the parsers are not built
/// to survive. Also gives the `Last-Modified` time of the copy downloaded,
/// which can differ from what [`server_version`] just said.
fn download(url: &str, header: &str) -> Result<(String, Option<DateTime<Utc>>), LoadError> {
    let mut response = http::get(url)
        .config()
        .timeout_connect(Some(STALL_TIMEOUT))
        .timeout_recv_response(Some(STALL_TIMEOUT))
        .timeout_per_read(Some(STALL_TIMEOUT))
        .build()
        .call()?;
    let modified = last_modified(&response);
    let body = response.body_mut().read_to_string()?;
    if !body.trim_start_matches('\u{feff}').starts_with(header) {
        return Err(format!("unexpected response from {url}").into());
    }
    Ok((body, modified))
}

/// How sure a refresh is that the database holds the server's newest copy.
/// Ordered from best to worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Freshness {
    /// It does.
    Current,
    /// The server answered, but the newest copy could not be checked for or
    /// downloaded, so the data might be outdated.
    Unconfirmed,
    /// The server could not be reached.
    Offline,
}

/// What a refresh did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Refreshed {
    /// Whether a copy was downloaded and imported, changing the data.
    pub imported: bool,
    pub freshness: Freshness,
}

/// Brings `feed` in the database at `db_path` up to date with `url`,
/// following [`plan`]. `header` is how the file's first line starts, and
/// `import` parses a downloaded body into the database (see
/// [`db::replace_feed`]). `force` downloads a copy even if the database is up to
/// date. `Ok` means the database holds data for the feed,
/// fresh or the newest available; [`Refreshed`] says whether it changed.
/// Blocking: run it off the UI thread.
pub fn refresh(
    feed: Feed,
    url: &str,
    header: &str,
    db_path: &Path,
    force: bool,
    import: impl FnOnce(&mut Connection, String) -> Result<(), LoadError>,
) -> Result<Refreshed, LoadError> {
    let name = format!("{feed:?}").to_lowercase();
    let started = Instant::now();
    let server = server_version(url);
    log::info!(
        "{name}: server check took {} ms",
        started.elapsed().as_millis()
    );

    let opened = Instant::now();
    let mut conn = open_db(db_path)?;
    let cached_at = db::cached_at(&conn, feed)?;
    let cached = db::server_modified(&conn, feed)?;
    log::debug!(
        "{name}: opened the database in {} ms",
        opened.elapsed().as_millis()
    );
    log::info!("{name}: server {server:?}, saved copy {cached:?}, downloaded {cached_at:?}");

    if !force && plan(server, cached_at.is_some(), cached) == Plan::UseCache {
        let freshness = match server {
            ServerVersion::Unreachable => {
                log::info!("{name}: server unreachable, using the database");
                Freshness::Offline
            }
            ServerVersion::Refused => {
                log::info!("{name}: the server refused the check, using the database");
                Freshness::Unconfirmed
            }
            ServerVersion::Modified(_) | ServerVersion::Unknown => {
                log::info!("{name}: the database is up to date");
                Freshness::Current
            }
        };
        return Ok(Refreshed {
            imported: false,
            freshness,
        });
    }

    let downloading = Instant::now();
    log::info!(
        "{name}: downloading a {} copy",
        if force { "fresh" } else { "newer" }
    );
    let result = download(url, header).and_then(|(body, modified)| {
        log::info!(
            "{name}: downloaded {} KiB in {} ms",
            body.len() / 1024,
            downloading.elapsed().as_millis()
        );
        let started = Instant::now();
        import(&mut conn, body)?;
        db::set_server_modified(&conn, feed, modified)?;
        log::info!("{name}: imported in {} ms", started.elapsed().as_millis());
        Ok(modified)
    });
    match result {
        Ok(modified) => {
            // A proxy can hand out an older copy than the one the server just
            // named.
            let older = match server {
                ServerVersion::Modified(newest) => modified.is_some_and(|got| got < newest),
                _ => false,
            };
            if older {
                log::warn!("{name}: the copy downloaded is older than the server's newest");
            }
            Ok(Refreshed {
                imported: true,
                freshness: if older {
                    Freshness::Unconfirmed
                } else {
                    Freshness::Current
                },
            })
        }
        // A failed import rolled back, so the previous data is still there.
        Err(e) if cached_at.is_some() => {
            log::warn!("Error updating {name}, using the cached copy instead: {e}");
            Ok(Refreshed {
                imported: false,
                freshness: if server == ServerVersion::Unreachable {
                    Freshness::Offline
                } else {
                    Freshness::Unconfirmed
                },
            })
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
        assert_eq!(plan(server, true, Some(at(100))), Plan::UseCache);
        assert_eq!(plan(server, true, Some(at(200))), Plan::UseCache);
    }

    #[test]
    fn an_older_or_missing_cache_is_downloaded() {
        let server = ServerVersion::Modified(at(100));
        assert_eq!(plan(server, true, Some(at(99))), Plan::Download);
        assert_eq!(plan(server, false, None), Plan::Download);
        assert_eq!(plan(server, true, None), Plan::Download, "of unknown age");
    }

    #[test]
    fn without_a_last_modified_time_the_data_is_downloaded() {
        assert_eq!(
            plan(ServerVersion::Unknown, true, Some(at(100))),
            Plan::Download
        );
        assert_eq!(plan(ServerVersion::Unknown, false, None), Plan::Download);
    }

    #[test]
    fn offline_the_cache_is_used() {
        assert_eq!(
            plan(ServerVersion::Unreachable, true, Some(at(100))),
            Plan::UseCache
        );
        assert_eq!(plan(ServerVersion::Unreachable, true, None), Plan::UseCache);
        assert_eq!(
            plan(ServerVersion::Unreachable, false, None),
            Plan::Download
        );
    }

    /// A port nothing listens on, so connecting fails at once.
    const UNREACHABLE: &str = "http://127.0.0.1:9/stops.txt";

    fn temp_db(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tasku_peatus_cache_test_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("timetables.sqlite")
    }

    /// An import that stores no rows, only the time it ran.
    fn import_nothing(conn: &mut Connection, _body: String) -> Result<(), LoadError> {
        Ok(db::replace_feed(conn, Feed::Stops, |_| Ok(()))?)
    }

    fn never_import(_: &mut Connection, _: String) -> Result<(), LoadError> {
        panic!("nothing must be imported")
    }

    /// A database at `path` holding one imported stops feed, written at `at`.
    fn cached(path: &Path) -> DateTime<Utc> {
        let mut conn = db::open(path).unwrap();
        db::replace_feed(&mut conn, Feed::Stops, |tx| {
            tx.execute(
                "INSERT INTO stops VALUES ('1', '1', 'Kept', 59.0, 24.0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        db::cached_at(&conn, Feed::Stops).unwrap().unwrap()
    }

    fn stop_count(path: &Path) -> i64 {
        db::open(path)
            .unwrap()
            .query_row("SELECT count(*) FROM stops", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn offline_the_database_is_used() {
        let path = temp_db("offline");
        cached(&path);
        let refreshed =
            refresh(Feed::Stops, UNREACHABLE, "ID;", &path, false, never_import).unwrap();
        assert!(!refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Offline);
        assert_eq!(stop_count(&path), 1);
    }

    #[test]
    fn offline_without_a_database_is_an_error_not_a_panic() {
        let path = temp_db("empty");
        assert!(refresh(Feed::Stops, UNREACHABLE, "ID;", &path, false, never_import).is_err());
    }

    /// Serves `body` as an HTML page to every request, like a captive portal.
    fn portal(body: &'static str) -> String {
        serve("200 OK", body, "", "")
    }

    /// Serves `body` to every request, with `head` or `get` (headers, each
    /// ending in CRLF) added to the responses to those methods.
    fn serve(
        status: &'static str,
        body: &'static str,
        head: &'static str,
        get: &'static str,
    ) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/stops.txt", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request);
                let headers = if request.starts_with(b"HEAD") {
                    head
                } else {
                    get
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
                    body.len()
                );
            }
        });
        url
    }

    #[test]
    fn a_captive_portal_page_keeps_the_database() {
        let url = portal("<html>Log in to the Wi-Fi</html>");
        let path = temp_db("portal");
        let written = cached(&path);

        let refreshed = refresh(Feed::Stops, &url, "ID;", &path, false, never_import).unwrap();
        assert!(!refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Unconfirmed);
        assert_eq!(stop_count(&path), 1);
        let conn = db::open(&path).unwrap();
        assert_eq!(db::cached_at(&conn, Feed::Stops).unwrap(), Some(written));
    }

    #[test]
    fn a_captive_portal_page_without_a_database_is_an_error() {
        let url = portal("<html>Log in to the Wi-Fi</html>");
        let path = temp_db("portal_empty");
        assert!(refresh(Feed::Stops, &url, "ID;", &path, false, never_import).is_err());
    }

    #[test]
    fn a_feed_body_is_imported() {
        let url = portal("\u{feff}ID;SiriID;Lat");
        let path = temp_db("feed");

        let mut received = String::new();
        let refreshed = refresh(Feed::Stops, &url, "ID;", &path, false, |conn, body| {
            received = body;
            import_nothing(conn, String::new())
        })
        .unwrap();
        assert!(refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Current);
        assert_eq!(received, "\u{feff}ID;SiriID;Lat");
        let conn = db::open(&path).unwrap();
        assert!(db::cached_at(&conn, Feed::Stops).unwrap().is_some());
    }

    /// The database was written just now, long after the server's date, but
    /// holds an older copy: how a schedule change was missed in December 2026.
    #[test]
    fn an_old_copy_downloaded_after_the_servers_date_is_replaced() {
        let date = "Last-Modified: Tue, 08 Dec 2020 13:18:46 GMT\r\n";
        let url = serve("200 OK", "ID;SiriID;Lat", date, date);
        let path = temp_db("old_copy");
        cached(&path);
        let modified = DateTime::parse_from_rfc2822("Tue, 08 Dec 2020 13:18:46 GMT")
            .unwrap()
            .to_utc();
        {
            let conn = db::open(&path).unwrap();
            let older = modified - chrono::TimeDelta::days(5);
            db::set_server_modified(&conn, Feed::Stops, Some(older)).unwrap();
        }

        let refreshed = refresh(Feed::Stops, &url, "ID;", &path, false, import_nothing).unwrap();
        assert!(refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Current);
        let conn = db::open(&path).unwrap();
        assert_eq!(
            db::server_modified(&conn, Feed::Stops).unwrap(),
            Some(modified)
        );

        // Now it is the server's copy, so the next start downloads nothing.
        let refreshed = refresh(Feed::Stops, &url, "ID;", &path, false, never_import).unwrap();
        assert!(!refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Current);
    }

    #[test]
    fn a_forced_refresh_downloads_even_an_up_to_date_copy() {
        let modified = "Last-Modified: Wed, 02 Dec 2026 10:00:00 GMT\r\n";
        let url = serve("200 OK", "ID;SiriID;Lat", modified, modified);
        let path = temp_db("forced");
        refresh(Feed::Stops, &url, "ID;", &path, false, import_nothing).unwrap();
        let refreshed = refresh(Feed::Stops, &url, "ID;", &path, true, import_nothing).unwrap();
        assert!(refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Current);
    }

    #[test]
    fn a_forced_refresh_without_a_connection_keeps_the_database() {
        let path = temp_db("forced_offline");
        cached(&path);
        let refreshed =
            refresh(Feed::Stops, UNREACHABLE, "ID;", &path, true, never_import).unwrap();
        assert!(!refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Offline);
        assert_eq!(stop_count(&path), 1);
    }

    #[test]
    fn a_refused_check_keeps_the_database_but_is_not_offline() {
        let url = serve("403 Forbidden", "Just a moment...", "", "");
        let path = temp_db("refused");
        cached(&path);
        let refreshed = refresh(Feed::Stops, &url, "ID;", &path, false, never_import).unwrap();
        assert!(!refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Unconfirmed);
    }

    #[test]
    fn a_download_older_than_the_servers_newest_is_not_confirmed() {
        let url = serve(
            "200 OK",
            "ID;SiriID;Lat",
            "Last-Modified: Tue, 08 Dec 2020 13:18:46 GMT\r\n",
            "Last-Modified: Thu, 03 Dec 2020 13:18:46 GMT\r\n",
        );
        let path = temp_db("older_download");
        let refreshed = refresh(Feed::Stops, &url, "ID;", &path, false, import_nothing).unwrap();
        assert!(refreshed.imported);
        assert_eq!(refreshed.freshness, Freshness::Unconfirmed);
    }

    #[test]
    fn a_failed_import_falls_back_to_the_database() {
        let url = portal("\u{feff}ID;SiriID;Lat");
        let path = temp_db("failed_import");
        cached(&path);

        refresh(Feed::Stops, &url, "ID;", &path, false, |_, _| {
            Err("bad feed".into())
        })
        .unwrap();
        assert_eq!(stop_count(&path), 1);
    }

    #[test]
    fn a_file_that_is_not_a_database_is_replaced() {
        let path = temp_db("garbage");
        fs::write(
            &path,
            "this is not a database, just some text that is long enough",
        )
        .unwrap();
        let conn = open_db(&path).unwrap();
        assert_eq!(db::cached_at(&conn, Feed::Stops).unwrap(), None);
    }
}
