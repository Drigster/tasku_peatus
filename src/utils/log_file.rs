//! Log files the app can show on its logs page.
//!
//! Every record still goes to the platform logger (logcat on Android,
//! `env_logger` elsewhere) as before. Records from the app at info level and
//! up, and warnings and errors from its dependencies, are also written to a
//! file in `logs/` in the cache directory: one file per run of the app, the
//! last [`KEPT_SESSIONS`] kept. A session's file that passes
//! [`MAX_FILE_BYTES`] is moved aside to a `.old` file and a new one started,
//! so a session that runs for days keeps its last two files' worth.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use chrono::{Local, NaiveDateTime};
use log::{Level, LevelFilter, Log, Metadata, Record};

use crate::utils::preferences::app_cache_dir;

/// Size at which the log file is moved aside and a new one started.
const MAX_FILE_BYTES: u64 = 512 * 1024;

/// The crate's log target prefix; its records are kept from info up.
const APP_TARGET: &str = "tasku_peatus";

/// Sessions whose logs are kept, this one included.
const KEPT_SESSIONS: usize = 5;

const SESSION_PREFIX: &str = "session-";
const SESSION_EXTENSION: &str = ".log";

/// This session's log file, once the logger is installed.
static SESSION_PATH: OnceLock<PathBuf> = OnceLock::new();

/// What the platform logger shows, once the logger is installed.
static PLATFORM_FILTER: OnceLock<LevelFilter> = OnceLock::new();

/// Whether the app's debug records go to the file too.
static DETAILED: AtomicBool = AtomicBool::new(false);

/// Starts or stops keeping the app's debug records in the file.
pub fn set_detailed(detailed: bool) {
    DETAILED.store(detailed, Ordering::Relaxed);
    update_max_level();
}

/// Lets through what the platform logger or the file wants.
fn update_max_level() {
    let file = if DETAILED.load(Ordering::Relaxed) {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    };
    if let Some(platform) = PLATFORM_FILTER.get() {
        log::set_max_level(file.max(*platform));
    }
}

fn logs_dir() -> PathBuf {
    app_cache_dir().join("logs")
}

/// A new session's file in `dir`, named by its start time so the names sort
/// in the order the sessions ran.
fn new_session_path(dir: &Path) -> PathBuf {
    let name = Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
    dir.join(format!("{SESSION_PREFIX}{name}{SESSION_EXTENSION}"))
}

/// The sessions' files in `dir`, oldest first.
fn session_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut sessions: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| session_name(path).is_some())
        .collect();
    sessions.sort();
    sessions
}

/// The part of a session's file name that says when it started.
fn session_name(path: &Path) -> Option<&str> {
    path.file_name()?
        .to_str()?
        .strip_prefix(SESSION_PREFIX)?
        .strip_suffix(SESSION_EXTENSION)
}

/// A session before this one whose log is still kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub path: PathBuf,
    /// Local time.
    pub started: NaiveDateTime,
}

/// The sessions before this one, newest first. Blocking.
pub fn earlier_sessions() -> Vec<Session> {
    earlier_sessions_in(&logs_dir(), SESSION_PATH.get().map(PathBuf::as_path))
}

fn earlier_sessions_in(dir: &Path, current: Option<&Path>) -> Vec<Session> {
    session_files(dir)
        .into_iter()
        .rev()
        .filter(|path| Some(path.as_path()) != current)
        .filter_map(|path| {
            let started =
                NaiveDateTime::parse_from_str(session_name(&path)?, "%Y-%m-%d_%H-%M-%S%.3f")
                    .ok()?;
            Some(Session { path, started })
        })
        .collect()
}

/// How much is kept of the log of `session`, or of this session's. Blocking.
pub fn size(session: Option<&Path>) -> u64 {
    session
        .or(SESSION_PATH.get().map(PathBuf::as_path))
        .map_or(0, size_of)
}

fn size_of(path: &Path) -> u64 {
    [path.to_path_buf(), old_path(path)]
        .iter()
        .filter_map(|path| fs::metadata(path).ok())
        .map(|metadata| metadata.len())
        .sum()
}

/// Deletes the oldest sessions' files in `dir` so that, with the one about to
/// start, at most `kept` sessions remain.
fn prune_sessions(dir: &Path, kept: usize) {
    let sessions = session_files(dir);
    let excess = sessions.len().saturating_sub(kept.saturating_sub(1));
    for path in &sessions[..excess] {
        let _ = fs::remove_file(old_path(path));
        let _ = fs::remove_file(path);
    }
}

fn old_path(path: &Path) -> PathBuf {
    path.with_extension("log.old")
}

/// Whether a record goes to the file: the app's from info up, or from debug up
/// in a `detailed` log, everything else only when it is a warning or an error.
fn kept_in_file(metadata: &Metadata, detailed: bool) -> bool {
    let target = metadata.target();
    let from_app = target == APP_TARGET || target.starts_with("tasku_peatus::");
    metadata.level()
        <= match (from_app, detailed) {
            (true, true) => Level::Debug,
            (true, false) => Level::Info,
            (false, _) => Level::Warn,
        }
}

/// One line of the file.
fn format_line(record: &Record) -> String {
    // Module paths are long; the part after the crate name says enough.
    let target = record
        .target()
        .strip_prefix("tasku_peatus::")
        .unwrap_or(record.target());
    format!(
        "{} {:<5} {target}: {}\n",
        Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        record.level(),
        record.args()
    )
}

struct LogFile {
    path: PathBuf,
    file: Option<File>,
    size: u64,
}

impl LogFile {
    fn open(path: PathBuf) -> Self {
        let mut log_file = LogFile {
            path,
            file: None,
            size: 0,
        };
        log_file.reopen();
        log_file
    }

    fn reopen(&mut self) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.size = self
            .file
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .map_or(0, |metadata| metadata.len());
    }

    fn write(&mut self, line: &str) {
        if self.size >= MAX_FILE_BYTES {
            self.file = None;
            let _ = fs::rename(&self.path, old_path(&self.path));
            self.reopen();
        }
        if let Some(file) = &mut self.file
            && file.write_all(line.as_bytes()).is_ok()
        {
            self.size += line.len() as u64;
        }
    }
}

/// Sends every record to the platform logger, and the ones
/// [`kept_in_file`] also to the log file.
struct Logger {
    platform: Box<dyn Log>,
    platform_filter: LevelFilter,
    file: Mutex<LogFile>,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        kept_in_file(metadata, DETAILED.load(Ordering::Relaxed)) || self.platform.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        if record.level() <= self.platform_filter && self.platform.enabled(record.metadata()) {
            self.platform.log(record);
        }
        if kept_in_file(record.metadata(), DETAILED.load(Ordering::Relaxed))
            && let Ok(mut file) = self.file.lock()
        {
            file.write(&format_line(record));
        }
    }

    fn flush(&self) {
        self.platform.flush();
    }
}

/// Installs the logger, with `platform` and its level filter for everything
/// it was already showing.
// Called from `main` on desktop and Sailfish, which is the binary, and from
// `android_main` in the library; the desktop library build has no caller.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn init(platform: Box<dyn Log>, platform_filter: LevelFilter) {
    let dir = logs_dir();
    // The single log file of the version before sessions.
    for name in ["tasku_peatus.log", "tasku_peatus.log.old"] {
        let _ = fs::remove_file(app_cache_dir().join(name));
    }
    let _ = fs::create_dir_all(&dir);
    prune_sessions(&dir, KEPT_SESSIONS);
    let path = SESSION_PATH.get_or_init(|| new_session_path(&dir)).clone();
    let logger: &'static Logger = Box::leak(Box::new(Logger {
        platform,
        platform_filter,
        file: Mutex::new(LogFile::open(path)),
    }));
    if log::set_logger(logger).is_ok() {
        let _ = PLATFORM_FILTER.set(platform_filter);
        update_max_level();
    }
}

/// The last `max_bytes` of the log in `session`, or of this session's, cut at
/// a line start. Blocking.
pub fn read_tail(session: Option<&Path>, max_bytes: u64) -> io::Result<String> {
    match session.or(SESSION_PATH.get().map(PathBuf::as_path)) {
        Some(path) => read_tail_of(path, max_bytes),
        None => Err(io::Error::other("logging to a file isn't set up")),
    }
}

fn read_tail_of(path: &Path, max_bytes: u64) -> io::Result<String> {
    let current = tail(path, max_bytes)?;
    let mut text = if (current.len() as u64) < max_bytes {
        tail(&old_path(path), max_bytes - current.len() as u64).unwrap_or_default()
    } else {
        String::new()
    };
    text.push_str(&current);
    Ok(text)
}

/// The last `max_bytes` of `path`, from the first full line. A missing file
/// is empty.
fn tail(path: &Path, max_bytes: u64) -> io::Result<String> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e),
    };
    let len = file.metadata()?.len();
    let start = len.saturating_sub(max_bytes);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if start > 0
        && let Some(newline) = text.find('\n')
    {
        text.drain(..=newline);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_log(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tasku_peatus_log_test_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("tasku_peatus.log")
    }

    fn metadata(target: &str, level: Level) -> Metadata<'_> {
        Metadata::builder().target(target).level(level).build()
    }

    #[test]
    fn the_size_includes_the_part_moved_aside() {
        let path = temp_log("size");
        assert_eq!(size_of(&path), 0, "no log yet");
        fs::write(&path, "12345").unwrap();
        assert_eq!(size_of(&path), 5);
        fs::write(old_path(&path), "123").unwrap();
        assert_eq!(size_of(&path), 8);
    }

    #[test]
    fn the_app_logs_from_info_and_dependencies_only_warnings() {
        let kept = |target, level| kept_in_file(&metadata(target, level), false);
        assert!(kept("tasku_peatus::hooks", Level::Info));
        assert!(kept("tasku_peatus", Level::Warn));
        assert!(!kept("tasku_peatus::hooks", Level::Debug));
        assert!(kept("ureq", Level::Warn));
        assert!(!kept("ureq", Level::Info));
        // A crate whose name only starts the same way is a dependency.
        assert!(!kept("tasku_peatus_extra", Level::Info));
    }

    #[test]
    fn a_detailed_log_adds_only_the_apps_debug_records() {
        let kept = |target, level| kept_in_file(&metadata(target, level), true);
        assert!(kept("tasku_peatus::hooks", Level::Debug));
        assert!(!kept("tasku_peatus::hooks", Level::Trace));
        assert!(!kept("ureq", Level::Info));
    }

    #[test]
    fn a_full_file_is_moved_aside_and_both_are_read() {
        let path = temp_log("rotate");
        let mut file = LogFile::open(path.clone());
        let line = format!("{}\n", "x".repeat(1023));
        for _ in 0..(MAX_FILE_BYTES / 1024) {
            file.write(&line);
        }
        file.write("first in the new file\n");
        assert!(old_path(&path).exists());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "first in the new file\n"
        );

        let tail = read_tail_of(&path, 2048 + 100).unwrap();
        assert!(tail.ends_with("first in the new file\n"));
        // Whole lines from the old file before it, never a cut one.
        assert!(
            tail.lines()
                .all(|line| line.len() == 1023 || line.starts_with("first"))
        );
        assert!(tail.lines().count() >= 2);
    }

    #[test]
    fn only_the_newest_sessions_are_kept() {
        let dir = temp_log("sessions").parent().unwrap().to_path_buf();
        for i in 1..=7 {
            let path = dir.join(format!("session-2026-12-0{i}_10-00-00.000.log"));
            fs::write(&path, "x").unwrap();
            fs::write(old_path(&path), "x").unwrap();
        }
        fs::write(dir.join("unrelated.txt"), "x").unwrap();

        prune_sessions(&dir, 5);

        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        // Room for the session about to start: the 4 newest stay.
        assert_eq!(
            left,
            [
                "session-2026-12-04_10-00-00.000.log",
                "session-2026-12-04_10-00-00.000.log.old",
                "session-2026-12-05_10-00-00.000.log",
                "session-2026-12-05_10-00-00.000.log.old",
                "session-2026-12-06_10-00-00.000.log",
                "session-2026-12-06_10-00-00.000.log.old",
                "session-2026-12-07_10-00-00.000.log",
                "session-2026-12-07_10-00-00.000.log.old",
                "unrelated.txt",
            ]
        );
    }

    #[test]
    fn session_names_sort_by_start_time() {
        let dir = Path::new("/logs");
        let first = new_session_path(dir);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(new_session_path(dir) > first);
    }

    #[test]
    fn a_missing_log_reads_as_empty() {
        let path = temp_log("missing");
        assert_eq!(read_tail_of(&path, 1000).unwrap(), "");
    }

    #[test]
    fn earlier_sessions_are_listed_newest_first_without_the_current_one() {
        let dir = temp_log("earlier").parent().unwrap().to_path_buf();
        let file = |day: u32| dir.join(format!("session-2026-12-{day:02}_10-00-00.250.log"));
        for day in [4, 6, 5] {
            fs::write(file(day), "").unwrap();
        }
        fs::write(dir.join("session-2026-12-04_10-00-00.250.log.old"), "").unwrap();
        fs::write(dir.join("other.log"), "").unwrap();
        let sessions = earlier_sessions_in(&dir, Some(&file(6)));
        let paths: Vec<_> = sessions.iter().map(|session| &session.path).collect();
        assert_eq!(paths, [&file(5), &file(4)]);
        assert_eq!(
            sessions[0].started.format("%d %H:%M").to_string(),
            "05 10:00"
        );
    }
}
