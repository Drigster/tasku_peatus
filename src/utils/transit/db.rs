//! The timetable database: stops from `stops.txt` and trips from `routes.txt`,
//! stored in SQLite so the app reads only what it shows.
//!
//! The layout keeps whole trips (like GTFS): a route variant has an ordered
//! list of stops, each trip of a variant has one time per stop. Departure rows
//! query the trips passing one stop; the planned trip view will follow one
//! trip along its stops.
//!
//! The two feeds are downloaded and replaced independently, each in one
//! transaction, so readers see either the old or the new data, never a mix.
//! WAL mode lets them keep reading while an import runs.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use geo::{Distance, Haversine, Point};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, Transaction, params};

use crate::utils::{
    preferences::app_cache_dir,
    settings::ShownTransport,
    transit::{
        parsers::{
            routes::{DEPOT_DESTINATION_KEY, RouteType},
            stops::StopRadius,
        },
        sisters,
    },
};

/// Bump on any change to [`SCHEMA`], and add a [`Step`] to [`MIGRATIONS`]
/// for it. An older database is migrated when no step from its version is a
/// [`Step::Rebuild`]; otherwise, or when it is newer, it is emptied and
/// rebuilt, and the next start downloads both feeds again.
pub const SCHEMA_VERSION: i32 = 5;

/// Changes a database from one schema version to the next, in the
/// transaction that checks the version.
type Migration = fn(&Transaction) -> rusqlite::Result<()>;

/// How a schema version is reached from the one before. The developer who
/// changes the schema decides which kind it is.
#[derive(Clone, Copy)]
#[allow(
    dead_code,
    reason = "for future schema changes; no step needs them yet"
)]
enum Step {
    /// Changes the database and keeps all its data. The user isn't asked.
    Keep(Migration),
    /// Changes the database, but leaves something blank that only a download
    /// fills, and the app works without it. The user can download the
    /// timetables again now, or later: the blanks fill the next time a feed
    /// is downloaded.
    Blank(Migration),
    /// The data can't be kept. The user is asked, then the database is
    /// emptied and downloaded again.
    Rebuild,
}

/// One step per schema version after the first: entry `i` takes a database
/// from version `i + 1` to `i + 2`.
const MIGRATIONS: [Step; SCHEMA_VERSION as usize - 1] = [
    Step::Keep(add_stop_sisters),
    Step::Keep(add_notice_feeds),
    Step::Keep(move_notices_to_table),
    Step::Keep(add_server_modified),
];

/// Version 2: stop sisters, worked out from the data already there.
fn add_stop_sisters(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE stop_sisters (
             stop_id TEXT PRIMARY KEY,
             sister_id TEXT NOT NULL
         ) WITHOUT ROWID;",
    )?;
    sisters::refresh_sisters(tx)
}

/// Version 3: the last announcements and disruptions downloaded, empty until
/// the Notices tab is next opened online.
fn add_notice_feeds(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(NOTICE_FEEDS)
}

/// The notice feeds as downloaded, so the Notices tab works offline.
const NOTICE_FEEDS: &str = "
CREATE TABLE notice_feeds (
    feed TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    fetched_at INTEGER NOT NULL
);
";

/// Version 4: each notice in a row of its own, kept after the site drops it
/// and remembering whether it was read. The saved feeds become its first
/// rows, so the offline copy stays.
fn move_notices_to_table(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(NOTICES)?;
    let saved: Vec<(String, String, i64)> = tx
        .prepare("SELECT feed, body, fetched_at FROM notice_feeds")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (feed, body, fetched_at) in saved {
        let Some(kind) = NoticeFeed::from_name(&feed) else {
            continue;
        };
        let at = DateTime::from_timestamp(fetched_at, 0).unwrap_or_else(Utc::now);
        match crate::utils::notices::feed_entries(&body, kind) {
            Ok(entries) => upsert_listed(tx, &entries, at)?,
            Err(e) => log::warn!("Could not move the saved {feed} feed: {e}"),
        }
    }
    tx.execute_batch("DROP TABLE notice_feeds")
}

/// Version 5: the server's date of each saved feed. Unknown for the feeds
/// already there, so the next refresh online downloads them once more; until
/// then they are used as they are.
fn add_server_modified(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE meta ADD COLUMN server_modified INTEGER")
}

/// The notices, one row each. Not in [`TABLES`], so rebuilding the
/// timetables keeps them and whether they were read.
const NOTICES: &str = "
CREATE TABLE IF NOT EXISTS notices (
    key TEXT PRIMARY KEY,
    -- Which feed it's from, as `NoticeFeed::name`.
    feed TEXT NOT NULL,
    -- The feed entry as downloaded, parsed again when shown.
    raw TEXT NOT NULL,
    -- Its place in the last download it was in.
    feed_order INTEGER NOT NULL,
    -- Whether the last download had it, and when one last did.
    listed INTEGER NOT NULL,
    last_listed INTEGER NOT NULL,
    -- Downloads since then that didn't have it, counting at most one per
    -- `MISS_GAP`, and when the last counted one was.
    misses INTEGER NOT NULL DEFAULT 0,
    last_miss INTEGER,
    read INTEGER NOT NULL DEFAULT 0
);
";

/// Which of the two notice feeds an entry is from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoticeFeed {
    Interruptions,
    Announcements,
}

impl NoticeFeed {
    pub fn name(self) -> &'static str {
        match self {
            NoticeFeed::Interruptions => "interruptions",
            NoticeFeed::Announcements => "announcements",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "interruptions" => Some(NoticeFeed::Interruptions),
            "announcements" => Some(NoticeFeed::Announcements),
            _ => None,
        }
    }
}

/// A notice entry of a download, to store.
#[derive(Debug, Clone, PartialEq)]
pub struct NoticeEntry {
    pub key: String,
    pub feed: NoticeFeed,
    pub raw: String,
}

/// A stored notice.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredNotice {
    pub key: String,
    pub feed: NoticeFeed,
    pub raw: String,
    pub feed_order: i64,
    /// Whether the last download had it.
    pub listed: bool,
    pub last_listed: DateTime<Utc>,
    pub read: bool,
}

/// How long a notice the site no longer lists is kept.
const NOTICE_KEPT_FOR: chrono::TimeDelta = chrono::TimeDelta::days(7);
/// Downloads without a notice it takes to delete it, on top of
/// [`NOTICE_KEPT_FOR`]: one download can briefly come back empty, and a
/// user who opens the app twice a month may have no other since.
const MISSES_TO_DELETE: i64 = 2;
/// Downloads closer together than this count as one miss, so a brief empty
/// answer seen a few times in a row is still one.
const MISS_GAP: chrono::TimeDelta = chrono::TimeDelta::hours(12);

const SCHEMA: &str = "
CREATE TABLE meta (
    feed TEXT PRIMARY KEY,
    cached_at INTEGER NOT NULL,
    -- The `Last-Modified` time the server gave the imported copy.
    server_modified INTEGER
);
CREATE TABLE stops (
    id TEXT PRIMARY KEY,
    siri_id TEXT NOT NULL,
    name TEXT NOT NULL,
    lat REAL NOT NULL,
    lon REAL NOT NULL
);
CREATE INDEX stops_lat_lon ON stops(lat, lon);
CREATE TABLE stop_sisters (
    stop_id TEXT PRIMARY KEY,
    sister_id TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE variants (
    id INTEGER PRIMARY KEY,
    transport TEXT NOT NULL,
    route_num TEXT NOT NULL,
    route_key TEXT NOT NULL,
    route_name TEXT NOT NULL,
    destination_key TEXT NOT NULL,
    destination_name TEXT NOT NULL,
    is_night INTEGER NOT NULL
);
CREATE TABLE variant_stops (
    variant_id INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    stop_id TEXT NOT NULL,
    PRIMARY KEY (variant_id, seq)
) WITHOUT ROWID;
CREATE INDEX variant_stops_stop ON variant_stops(stop_id);
CREATE TABLE special_days (
    variant_id INTEGER NOT NULL,
    day INTEGER NOT NULL,
    weekday INTEGER NOT NULL,
    PRIMARY KEY (variant_id, day)
) WITHOUT ROWID;
CREATE TABLE trips (
    id INTEGER PRIMARY KEY,
    variant_id INTEGER NOT NULL,
    weekdays INTEGER NOT NULL,
    valid_from INTEGER NOT NULL,
    valid_to INTEGER NOT NULL
);
CREATE INDEX trips_variant ON trips(variant_id);
CREATE TABLE stop_times (
    trip_id INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    minute INTEGER NOT NULL,
    PRIMARY KEY (trip_id, seq)
) WITHOUT ROWID;
";

/// Every table [`SCHEMA`] creates, and any a previous version did.
const TABLES: [&str; 9] = [
    "notice_feeds",
    "meta",
    "stops",
    "stop_sisters",
    "variants",
    "variant_stops",
    "special_days",
    "trips",
    "stop_times",
];

/// One of the two downloaded files.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Feed {
    Stops,
    Routes,
}

impl Feed {
    fn name(self) -> &'static str {
        match self {
            Feed::Stops => "stops",
            Feed::Routes => "routes",
        }
    }

    /// The tables holding this feed's data, emptied before an import.
    fn tables(self) -> &'static [&'static str] {
        match self {
            Feed::Stops => &["stops"],
            Feed::Routes => &[
                "variants",
                "variant_stops",
                "special_days",
                "trips",
                "stop_times",
            ],
        }
    }
}

/// A service day's minutes keep counting past midnight; its runs from this
/// minute on run on the next calendar day.
pub(crate) const MINUTES_PER_DAY: u32 = 24 * 60;

/// By this time the night before's runs after midnight have all left: the
/// latest in the feed is at 04:05, and 06:00 leaves room for lateness.
pub(crate) const NIGHT_ENDS_MINUTES: u32 = 6 * 60;

/// One timetabled departure from a stop on a given service day.
#[derive(Debug, Clone, PartialEq)]
pub struct TimetableEntry {
    pub route_type: RouteType,
    /// Minutes after midnight of the service day; past midnight keeps counting
    /// (00:04 is 1444). The previous day's runs after midnight come with a
    /// day taken off (its 1444 is 4), so they count from the same midnight as
    /// the live feed after midnight.
    pub minute: u32,
    pub destination_name: String,
    pub to_depot: bool,
    /// The trip this time belongs to, and the stop's place in it. A loop
    /// passes the same stop twice in one trip, so the place tells them apart.
    pub trip: TripRef,
}

/// One stop's place in one trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TripRef {
    pub trip_id: i64,
    pub seq: u32,
}

/// A stop on a trip, with the trip's time there.
#[derive(Debug, Clone, PartialEq)]
pub struct TripStop {
    pub seq: u32,
    pub stop_id: String,
    /// Empty if the stops feed doesn't have the stop: the two feeds are
    /// updated separately.
    pub name: String,
    pub minute: u32,
}

pub fn path() -> PathBuf {
    app_cache_dir().join("timetables.sqlite")
}

/// How long to wait for another connection to let go of the database.
const BUSY_TIMEOUT: Duration = Duration::from_secs(30);

/// Opens the database at `path`, creating it or rebuilding it on a schema
/// version change.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    // Readers keep reading the old data while an import writes the new.
    switch_to_wal(&conn)?;
    // The data can always be downloaded again, so a lost last transaction
    // after a power cut is fine; NORMAL skips an fsync per commit.
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    ensure_schema(&mut conn)?;
    Ok(conn)
}

/// Puts the database in WAL mode, which does nothing if it already is. On the
/// first start the stops and routes refreshes do this to the new file at the
/// same time, and SQLite then fails one of them at once, without waiting for
/// the busy timeout, so the waiting is done here.
fn switch_to_wal(conn: &Connection) -> rusqlite::Result<()> {
    let started = Instant::now();
    loop {
        match conn.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(())) {
            Err(e)
                if e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
                    && started.elapsed() < BUSY_TIMEOUT =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

/// Opens an existing database for reading, without the schema check and
/// setup [`open`] does (which takes a write lock): for the app's queries once
/// a refresh has opened it.
pub fn open_reader(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    Ok(conn)
}

#[cfg(test)]
pub fn open_in_memory() -> rusqlite::Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    ensure_schema(&mut conn)?;
    Ok(conn)
}

fn ensure_schema(conn: &mut Connection) -> rusqlite::Result<()> {
    // Immediate, so two connections opening a new file at once don't both
    // try to create the tables.
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version: i32 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == SCHEMA_VERSION {
        return tx.commit();
    }
    match upgrade_for(version, &MIGRATIONS) {
        Upgrade::Silent | Upgrade::Blank { .. } if version != 0 => {
            log::info!("Timetable database is version {version}, migrating to {SCHEMA_VERSION}");
            for step in &MIGRATIONS[version as usize - 1..] {
                match step {
                    Step::Keep(migrate) | Step::Blank(migrate) => migrate(&tx)?,
                    Step::Rebuild => unreachable!("upgrade_for rebuilds across this step"),
                }
            }
        }
        _ => {
            if version != 0 {
                log::info!(
                    "Timetable database is version {version}, rebuilding as {SCHEMA_VERSION}"
                );
            }
            recreate(&tx)?;
        }
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()
}

/// Drops every table and creates the current schema, empty.
fn recreate(tx: &Transaction) -> rusqlite::Result<()> {
    for table in TABLES {
        tx.execute_batch(&format!("DROP TABLE IF EXISTS {table}"))?;
    }
    tx.execute_batch(SCHEMA)?;
    tx.execute_batch(NOTICES)
}

/// What opening a database of an older or newer version means for the user.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Upgrade {
    /// It opens as it is, migrates keeping all its data, or is new.
    Silent,
    /// It migrates, but leaves data blank until the next download. The user
    /// can download the timetables again now or later.
    Blank { version: i32 },
    /// It has to be emptied and the timetables downloaded again.
    Rebuild { version: i32 },
}

/// What opening a database at `version` with `migrations` (one [`Step`] per
/// version after the first) means for the user.
fn upgrade_for(version: i32, migrations: &[Step]) -> Upgrade {
    let current = migrations.len() as i32 + 1;
    if version == 0 || version == current {
        return Upgrade::Silent;
    }
    if version < 0 || version > current {
        return Upgrade::Rebuild { version };
    }
    let steps = &migrations[version as usize - 1..];
    if steps.iter().any(|step| matches!(step, Step::Rebuild)) {
        Upgrade::Rebuild { version }
    } else if steps.iter().any(|step| matches!(step, Step::Blank(_))) {
        Upgrade::Blank { version }
    } else {
        Upgrade::Silent
    }
}

/// What opening the database at `path` would mean for the user, see
/// [`Upgrade`]. Only reads, so the user can be asked before anything
/// changes.
pub fn upgrade(path: &Path) -> rusqlite::Result<Upgrade> {
    if !path.exists() {
        return Ok(Upgrade::Silent);
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok(upgrade_for(version, &MIGRATIONS))
}

/// Empties the database at `path` into the current schema, so the next
/// refresh downloads both feeds: for a user who chose to download the
/// timetables again.
pub fn rebuild(path: &Path) -> rusqlite::Result<()> {
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    recreate(&tx)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()
}

/// When `feed` was last imported, or `None` if it never was.
pub fn cached_at(conn: &Connection, feed: Feed) -> rusqlite::Result<Option<DateTime<Utc>>> {
    let timestamp: Option<i64> = conn
        .query_row(
            "SELECT cached_at FROM meta WHERE feed = ?1",
            [feed.name()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(timestamp.and_then(|timestamp| DateTime::from_timestamp(timestamp, 0)))
}

/// The server's `Last-Modified` time of the copy of `feed` in the database,
/// or `None` if it isn't known.
pub fn server_modified(conn: &Connection, feed: Feed) -> rusqlite::Result<Option<DateTime<Utc>>> {
    let timestamp: Option<i64> = conn
        .query_row(
            "SELECT server_modified FROM meta WHERE feed = ?1",
            [feed.name()],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    Ok(timestamp.and_then(|timestamp| DateTime::from_timestamp(timestamp, 0)))
}

/// Records the server's `Last-Modified` time of the copy of `feed` just
/// imported. [`replace_feed`] clears it, so data never keeps the date of the
/// copy before it.
pub fn set_server_modified(
    conn: &Connection,
    feed: Feed,
    modified: Option<DateTime<Utc>>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE meta SET server_modified = ?2 WHERE feed = ?1",
        params![feed.name(), modified.map(|modified| modified.timestamp())],
    )?;
    Ok(())
}

/// Replaces `feed`'s data with what `fill` inserts, in one transaction: if
/// `fill` fails, the previous data stays as it was.
pub fn replace_feed(
    conn: &mut Connection,
    feed: Feed,
    fill: impl FnOnce(&Transaction) -> rusqlite::Result<()>,
) -> rusqlite::Result<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for table in feed.tables() {
        tx.execute(&format!("DELETE FROM {table}"), [])?;
    }
    fill(&tx)?;
    // Worked out from both feeds, so again after either.
    sisters::refresh_sisters(&tx)?;
    tx.execute(
        "INSERT OR REPLACE INTO meta (feed, cached_at) VALUES (?1, ?2)",
        params![feed.name(), Utc::now().timestamp()],
    )?;
    tx.commit()
}

/// Records a download of both notice feeds at `now`: adds and updates the
/// notices in it, counts a miss for each one it left out, and deletes those
/// left out for [`NOTICE_KEPT_FOR`] and [`MISSES_TO_DELETE`] downloads.
/// Returns how many were deleted.
pub fn record_notices(
    conn: &mut Connection,
    entries: &[NoticeEntry],
    now: DateTime<Utc>,
) -> rusqlite::Result<usize> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    // Every notice misses this download until the upsert finds it in it,
    // which clears its misses again.
    tx.execute("UPDATE notices SET listed = 0", [])?;
    tx.execute(
        "UPDATE notices SET misses = misses + 1, last_miss = ?1
         WHERE last_miss IS NULL OR last_miss <= ?2",
        params![now.timestamp(), (now - MISS_GAP).timestamp()],
    )?;
    upsert_listed(&tx, entries, now)?;
    let deleted = tx.execute(
        "DELETE FROM notices
         WHERE listed = 0 AND last_listed <= ?1 AND misses >= ?2",
        params![(now - NOTICE_KEPT_FOR).timestamp(), MISSES_TO_DELETE],
    )?;
    tx.commit()?;
    Ok(deleted)
}

/// Stores `entries` as listed in a download at `at`, keeping whether they
/// were read and clearing their misses.
fn upsert_listed(
    tx: &Transaction,
    entries: &[NoticeEntry],
    at: DateTime<Utc>,
) -> rusqlite::Result<()> {
    let mut upsert = tx.prepare(
        "INSERT INTO notices (key, feed, raw, feed_order, listed, last_listed)
         VALUES (?1, ?2, ?3, ?4, 1, ?5)
         ON CONFLICT (key) DO UPDATE SET
             feed = excluded.feed,
             raw = excluded.raw,
             feed_order = excluded.feed_order,
             listed = 1,
             last_listed = excluded.last_listed,
             misses = 0,
             last_miss = NULL",
    )?;
    for (order, entry) in entries.iter().enumerate() {
        upsert.execute(params![
            entry.key,
            entry.feed.name(),
            entry.raw,
            order as i64,
            at.timestamp()
        ])?;
    }
    Ok(())
}

/// Every stored notice, in no particular order.
pub fn stored_notices(conn: &Connection) -> rusqlite::Result<Vec<StoredNotice>> {
    conn.prepare("SELECT key, feed, raw, feed_order, listed, last_listed, read FROM notices")?
        .query_map([], |row| {
            let feed: String = row.get(1)?;
            let last_listed: i64 = row.get(5)?;
            Ok((
                StoredNotice {
                    key: row.get(0)?,
                    feed: NoticeFeed::Announcements,
                    raw: row.get(2)?,
                    feed_order: row.get(3)?,
                    listed: row.get(4)?,
                    last_listed: DateTime::from_timestamp(last_listed, 0).unwrap_or_default(),
                    read: row.get(6)?,
                },
                feed,
            ))
        })?
        .filter_map(|row| match row {
            Ok((notice, feed)) => {
                NoticeFeed::from_name(&feed).map(|feed| Ok(StoredNotice { feed, ..notice }))
            }
            Err(e) => Some(Err(e)),
        })
        .collect()
}

/// Marks the notices with these keys as read.
pub fn mark_notices_read(conn: &mut Connection, keys: &[String]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    {
        let mut mark = tx.prepare("UPDATE notices SET read = 1 WHERE key = ?1")?;
        for key in keys {
            mark.execute([key])?;
        }
    }
    tx.commit()
}

/// Served stops within `radius_meters` of a point, nearest first.
pub fn stops_near(
    conn: &Connection,
    lat: f64,
    lon: f64,
    radius_meters: f64,
    transport: ShownTransport,
) -> rusqlite::Result<Vec<StopRadius>> {
    // A bounding box narrows it down through the index, then the exact
    // distance decides. The margin covers the box's flat-earth approximation.
    let lat_delta = meters_to_degrees_lat(radius_meters + 5.0);
    let lon_delta = meters_to_degrees_lon(radius_meters + 5.0, lat);
    let center = Point::new(lon, lat);

    // stops.txt lists every stop ever defined, including temporary and
    // retired ones; about two thirds appear in no route, so they'd only show
    // "No departures".
    let mut statement = conn.prepare_cached(
        "SELECT id, siri_id, name, lat, lon, ss.sister_id FROM stops
         LEFT JOIN stop_sisters ss ON ss.stop_id = stops.id
         WHERE lat BETWEEN ?1 AND ?2 AND lon BETWEEN ?3 AND ?4
           AND trim(id) != ''
           AND EXISTS (SELECT 1 FROM variant_stops vs
                       JOIN variants v ON v.id = vs.variant_id
                       WHERE vs.stop_id = stops.id
                         AND CASE v.transport WHEN 'tram' THEN ?5
                                              WHEN 'trol' THEN ?6
                                              ELSE ?7 END)",
    )?;
    let rows = statement.query_map(
        params![
            lat - lat_delta,
            lat + lat_delta,
            lon - lon_delta,
            lon + lon_delta,
            transport.trams,
            transport.trolleybuses,
            transport.buses,
        ],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        },
    )?;

    let mut stops = Vec::new();
    for row in rows {
        let (stop_id, siri_id, name, stop_lat, stop_lon, sister_id) = row?;
        let distance = Haversine.distance(center, Point::new(stop_lon, stop_lat));
        if distance > radius_meters {
            continue;
        }
        stops.push(StopRadius {
            stop_id,
            siri_id,
            name,
            sister_id,
            distance: Some(distance as u64),
        });
    }
    stops.sort_by(|a, b| a.distance.cmp(&b.distance).then(a.stop_id.cmp(&b.stop_id)));
    Ok(stops)
}

/// A served stop as search lists it, with the routes that stop there.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchStop {
    pub stop_id: String,
    pub siri_id: String,
    pub name: String,
    /// The stop across the road, see [`sisters`].
    pub sister_id: Option<String>,
    /// Trams first, then trolleybuses, buses and the rest; by number within
    /// each.
    pub routes: Vec<RouteType>,
}

/// Every stop that a route serves, by name and id, for search. A route that
/// only runs to the depot at a stop, like T2 at Viru 12102-1, isn't listed
/// among the stop's routes. The stop itself is still found. Blocking.
pub fn search_stops(conn: &Connection) -> rusqlite::Result<Vec<SearchStop>> {
    let mut statement = conn.prepare_cached(
        "SELECT s.id, s.siri_id, s.name, v.transport, v.route_num, ss.sister_id,
                MAX(v.destination_key != ?1)
         FROM stops s
         LEFT JOIN stop_sisters ss ON ss.stop_id = s.id
         JOIN variant_stops vs ON vs.stop_id = s.id
         JOIN variants v ON v.id = vs.variant_id
         WHERE trim(s.id) != ''
         GROUP BY s.id, v.transport, v.route_num
         ORDER BY s.id",
    )?;
    let rows = statement.query_map([DEPOT_DESTINATION_KEY], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, bool>(6)?,
        ))
    })?;
    let mut stops: Vec<SearchStop> = Vec::new();
    let mut routes: Vec<(String, String)> = Vec::new();
    let finish = |stop: &mut SearchStop, routes: &mut Vec<(String, String)>| {
        routes.sort_by(|a, b| {
            transport_order(&a.0)
                .cmp(&transport_order(&b.0))
                .then(a.0.cmp(&b.0))
                .then(a.1.len().cmp(&b.1.len()))
                .then(a.1.cmp(&b.1))
        });
        stop.routes = routes.drain(..).map(RouteType::from).collect();
    };
    for row in rows {
        let (stop_id, siri_id, name, transport, route_num, sister_id, not_depot_only) = row?;
        if stops.last().is_none_or(|stop| stop.stop_id != stop_id) {
            if let Some(stop) = stops.last_mut() {
                finish(stop, &mut routes);
            }
            stops.push(SearchStop {
                stop_id,
                siri_id,
                name,
                sister_id,
                routes: Vec::new(),
            });
        }
        if not_depot_only {
            routes.push((transport, route_num));
        }
    }
    if let Some(stop) = stops.last_mut() {
        finish(stop, &mut routes);
    }
    Ok(stops)
}

fn transport_order(transport: &str) -> u8 {
    match transport {
        "tram" => 0,
        "trol" => 1,
        "bus" => 2,
        "nightbus" => 3,
        _ => 4,
    }
}

/// The stops in `ids` that the stops feed has, wherever they are: the
/// favourites. With a `location` (lat, lon) they get their distance and come
/// nearest first; without one, by name.
pub fn stops_by_id(
    conn: &Connection,
    ids: &[String],
    location: Option<(f64, f64)>,
) -> rusqlite::Result<Vec<StopRadius>> {
    let mut statement = conn.prepare_cached(
        "SELECT siri_id, name, lat, lon, ss.sister_id FROM stops
             LEFT JOIN stop_sisters ss ON ss.stop_id = stops.id
             WHERE id = ?1",
    )?;
    let mut stops = Vec::new();
    for id in ids {
        let found = statement
            .query_row([id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, f64>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .optional()?;
        let Some((siri_id, name, lat, lon, sister_id)) = found else {
            continue;
        };
        let distance = location.map(|(user_lat, user_lon)| {
            Haversine.distance(Point::new(user_lon, user_lat), Point::new(lon, lat)) as u64
        });
        stops.push(StopRadius {
            stop_id: id.clone(),
            siri_id,
            name,
            sister_id,
            distance,
        });
    }
    stops.sort_by(|a, b| {
        a.distance
            .cmp(&b.distance)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.stop_id.cmp(&b.stop_id))
    });
    Ok(stops)
}

/// Every timetabled departure from `stop_id` on service day `day` (a feed day
/// number) whose calendar weekday is `weekday` (1 = Monday … 7 = Sunday),
/// ordered by minute.
///
/// A variant's special days can swap in another weekday's timetable (holidays
/// running the Sunday one) or take it out of service (weekday 0, which no
/// trip's weekday bits include).
pub fn stop_timetable(
    conn: &Connection,
    stop_id: &str,
    day: u32,
    weekday: u8,
) -> rusqlite::Result<Vec<TimetableEntry>> {
    day_timetable(conn, stop_id, day, weekday, 0)
}

/// The timetable [`stop_timetable`] gives for `day`, plus, when `now_minutes`
/// is in the small hours, the previous service day's runs after midnight
/// (its minutes from 1440 on), moved back a day: at 00:30 the night before's
/// 24:42 run is still to come, at minute 42. The live feed also counts from
/// the new midnight then, so the two match.
///
/// Later in the day those runs have all left, so they aren't looked up: that
/// takes as long again as the day's own timetable.
///
/// Today's own runs after midnight stay in: the result is kept for the whole
/// service day, and by evening they are the next runs.
pub fn service_timetable(
    conn: &Connection,
    stop_id: &str,
    day: u32,
    weekday: u8,
    now_minutes: u32,
) -> rusqlite::Result<Vec<TimetableEntry>> {
    let entries = stop_timetable(conn, stop_id, day, weekday)?;
    if now_minutes >= NIGHT_ENDS_MINUTES {
        return Ok(entries);
    }
    let night_before = day_timetable(
        conn,
        stop_id,
        day.saturating_sub(1),
        previous_weekday(weekday),
        MINUTES_PER_DAY,
    )?;
    Ok(merge_night_before(entries, night_before))
}

/// Adds the night before's runs after midnight to today's timetable, a day
/// earlier. Where both days have a run on the same route at the same minute,
/// only the night before's is kept: it comes first, so a live departure at
/// that minute is matched to it, and the row doesn't list the time twice.
fn merge_night_before(
    today: Vec<TimetableEntry>,
    night_before: Vec<TimetableEntry>,
) -> Vec<TimetableEntry> {
    if night_before.is_empty() {
        return today;
    }
    let mut entries: Vec<TimetableEntry> = night_before
        .into_iter()
        .map(|entry| TimetableEntry {
            minute: entry.minute - MINUTES_PER_DAY,
            ..entry
        })
        .collect();
    let night_count = entries.len();
    for entry in today {
        let taken = entries[..night_count]
            .iter()
            .any(|night| night.minute == entry.minute && night.route_type == entry.route_type);
        if !taken {
            entries.push(entry);
        }
    }
    // Stable, so at equal minutes the night before's runs stay first.
    entries.sort_by_key(|entry| entry.minute);
    entries
}

/// The departures from `stop_id` on service day `day` from minute
/// `from_minute` on, ordered by minute.
fn day_timetable(
    conn: &Connection,
    stop_id: &str,
    day: u32,
    weekday: u8,
    from_minute: u32,
) -> rusqlite::Result<Vec<TimetableEntry>> {
    let mut statement = conn.prepare_cached(
        "SELECT v.transport, v.route_num, v.destination_name, v.destination_key, st.minute,
                st.trip_id, st.seq
         FROM variant_stops vs
         JOIN variants v ON v.id = vs.variant_id
         JOIN trips t ON t.variant_id = vs.variant_id
         JOIN stop_times st ON st.trip_id = t.id AND st.seq = vs.seq
         LEFT JOIN special_days sd ON sd.variant_id = v.id AND sd.day = ?2
         WHERE vs.stop_id = ?1
           AND st.minute >= ?4
           AND t.valid_from <= ?2 AND (t.valid_to = 0 OR t.valid_to >= ?2)
           AND (t.weekdays >> COALESCE(sd.weekday, ?3)) & 1 = 1
         ORDER BY st.minute, v.id",
    )?;
    let rows = statement.query_map(params![stop_id, day, weekday, from_minute], |row| {
        let destination_key: String = row.get(3)?;
        Ok(TimetableEntry {
            route_type: RouteType::from((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            destination_name: row.get(2)?,
            to_depot: destination_key == DEPOT_DESTINATION_KEY,
            minute: row.get(4)?,
            trip: TripRef {
                trip_id: row.get(5)?,
                seq: row.get(6)?,
            },
        })
    })?;
    rows.collect()
}

/// The weekday before `weekday` (1 = Monday … 7 = Sunday).
fn previous_weekday(weekday: u8) -> u8 {
    (weekday + 5) % 7 + 1
}

/// Every stop of a trip with its time, in the order the trip calls at them.
/// Stops the trip passes without a time are left out.
pub fn trip_stops(conn: &Connection, trip_id: i64) -> rusqlite::Result<Vec<TripStop>> {
    let mut statement = conn.prepare_cached(
        "SELECT st.seq, vs.stop_id, COALESCE(s.name, ''), st.minute
         FROM stop_times st
         JOIN trips t ON t.id = st.trip_id
         JOIN variant_stops vs ON vs.variant_id = t.variant_id AND vs.seq = st.seq
         LEFT JOIN stops s ON s.id = vs.stop_id
         WHERE st.trip_id = ?1
         ORDER BY st.seq",
    )?;
    let rows = statement.query_map([trip_id], |row| {
        Ok(TripStop {
            seq: row.get(0)?,
            stop_id: row.get(1)?,
            name: row.get(2)?,
            minute: row.get(3)?,
        })
    })?;
    rows.collect()
}

/// Destination names of every depot run. The live feed reports a destination
/// name but no destination key, so this is how a live-only departure is
/// recognised as a depot run.
pub fn depot_destinations(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT DISTINCT destination_name FROM variants WHERE destination_key = ?1",
    )?;
    let rows = statement.query_map([DEPOT_DESTINATION_KEY], |row| row.get(0))?;
    rows.collect()
}

fn meters_to_degrees_lat(meters: f64) -> f64 {
    meters / 111_320.0
}

fn meters_to_degrees_lon(meters: f64, latitude_deg: f64) -> f64 {
    let lat_rad = latitude_deg.to_radians();
    meters / (111_320.0 * lat_rad.cos())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{self, CENTER, HOLIDAY_GROUP_1, SATURDAY, WEDNESDAY};

    fn minutes(entries: &[TimetableEntry], route_type: &RouteType) -> Vec<u32> {
        entries
            .iter()
            .filter(|entry| &entry.route_type == route_type)
            .map(|entry| entry.minute)
            .collect()
    }

    fn bus(number: &str) -> RouteType {
        RouteType::Bus(number.into())
    }

    // --- nearby stops ----------------------------------------------------

    #[test]
    fn stops_near_are_served_ones_nearest_first() {
        let conn = test_fixtures::db();
        let found =
            stops_near(&conn, CENTER.0, CENTER.1, 150.0, ShownTransport::default()).unwrap();

        let ids: Vec<&str> = found.iter().map(|stop| stop.stop_id.as_str()).collect();
        // 10003-1 (28 m) and area aK1 (111 m) are close but have no routes;
        // 10004-1 is 300 m away.
        assert_eq!(ids, ["10001-1", "10001-2", "10002-1"]);

        let distances: Vec<u64> = found.iter().map(|stop| stop.distance.unwrap()).collect();
        assert_eq!(distances[0], 0);
        assert!((43..=46).contains(&distances[1]), "{distances:?}");
        assert!((110..=113).contains(&distances[2]), "{distances:?}");
        assert_eq!(found[2].siri_id, "1003");
        assert_eq!(found[2].name, "Kaubamaja");
        // The name carried over from the row above in stops.txt.
        assert_eq!(found[1].name, "Viru");
    }

    #[test]
    fn a_wider_radius_reaches_further_stops() {
        let conn = test_fixtures::db();
        let found =
            stops_near(&conn, CENTER.0, CENTER.1, 350.0, ShownTransport::default()).unwrap();
        assert_eq!(found.last().unwrap().stop_id, "10004-1");
    }

    #[test]
    fn nothing_near_a_point_far_from_every_stop() {
        let conn = test_fixtures::db();
        assert!(
            stops_near(&conn, 58.0, 26.0, 150.0, ShownTransport::default())
                .unwrap()
                .is_empty()
        );
    }

    // --- search -----------------------------------------------------------

    #[test]
    fn search_lists_served_stops_with_their_routes() {
        let conn = test_fixtures::db();
        let stops = search_stops(&conn).unwrap();
        let viru = stops.iter().find(|stop| stop.stop_id == "10001-1").unwrap();
        assert_eq!(viru.name, "Viru");
        assert_eq!(viru.siri_id, "1001");
        assert_eq!(
            viru.routes.first(),
            Some(&RouteType::Tram("T1".to_string()))
        );
        assert!(viru.routes.contains(&RouteType::Trol("3".to_string())));
        assert!(viru.routes.contains(&RouteType::Bus("5".to_string())));
        // Unserved and unparsable stops aren't searchable.
        assert!(
            !stops
                .iter()
                .any(|stop| stop.name == "Tühi peatus" || stop.name == "Vigane")
        );
    }

    // --- favourites -------------------------------------------------------

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn favourites_are_found_wherever_they_are_nearest_first() {
        let conn = test_fixtures::db();
        // Kadriorg is far from Viru; Hobujaama is 300 m away.
        let found = stops_by_id(
            &conn,
            &ids(&["10011-1", "10004-1", "10001-1"]),
            Some(CENTER),
        )
        .unwrap();
        let order: Vec<&str> = found.iter().map(|stop| stop.stop_id.as_str()).collect();
        assert_eq!(order, ["10001-1", "10004-1", "10011-1"]);
        assert_eq!(found[0].distance, Some(0));
        assert!(found[1].distance.unwrap() > 250);
        assert_eq!(found[2].name, "Kadriorg");
    }

    #[test]
    fn without_a_location_favourites_have_no_distance_and_go_by_name() {
        let conn = test_fixtures::db();
        let found = stops_by_id(
            &conn,
            &ids(&["10002-1", "10011-1", "10001-2", "10001-1"]),
            None,
        )
        .unwrap();
        let shown: Vec<(&str, &str)> = found
            .iter()
            .map(|stop| (stop.name.as_str(), stop.stop_id.as_str()))
            .collect();
        // Two platforms named Viru stay apart.
        assert_eq!(
            shown,
            [
                ("Kadriorg", "10011-1"),
                ("Kaubamaja", "10002-1"),
                ("Viru", "10001-1"),
                ("Viru", "10001-2")
            ]
        );
        assert!(found.iter().all(|stop| stop.distance.is_none()));
    }

    #[test]
    fn a_favourite_the_stops_feed_dropped_is_skipped() {
        let conn = test_fixtures::db();
        let found = stops_by_id(&conn, &ids(&["99999-9", "10001-1"]), None).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].stop_id, "10001-1");
    }

    // --- timetables -------------------------------------------------------

    #[test]
    fn a_stop_timetable_has_that_days_trips_in_order() {
        let conn = test_fixtures::db();
        let viru = stop_timetable(&conn, "10001-1", WEDNESDAY, 3).unwrap();

        // Bus 5: main variant 480, 510, 900, 1430; short variant 495; depot
        // run 1300. Weekend-only 540 is not there.
        assert_eq!(minutes(&viru, &bus("5")), [480, 495, 510, 900, 1300, 1430]);
        // The expired 485 tram trip (valid to day 20005) is filtered out.
        assert_eq!(minutes(&viru, &RouteType::Tram("T1".into())), [470, 500]);
        assert!(viru.windows(2).all(|pair| pair[0].minute <= pair[1].minute));

        let depot = viru.iter().find(|entry| entry.minute == 1300).unwrap();
        assert!(depot.to_depot);
        assert_eq!(depot.destination_name, "Pärnu mnt depoo");
        assert!(
            !viru
                .iter()
                .find(|entry| entry.minute == 480)
                .unwrap()
                .to_depot
        );
    }

    #[test]
    fn odd_weekday_sets_run_on_exactly_their_days() {
        let conn = test_fixtures::db();
        let trol = RouteType::Trol("3".into());
        // 700 weekends, 720 Monday to Friday, 730 Monday to Thursday, 800 daily.
        let on = |day: u32, weekday: u8| {
            minutes(
                &stop_timetable(&conn, "10001-1", day, weekday).unwrap(),
                &trol,
            )
        };
        assert_eq!(on(WEDNESDAY, 3), [720, 730, 800]);
        assert_eq!(on(WEDNESDAY + 2, 5), [720, 800]);
        assert_eq!(on(SATURDAY, 6), [700, 800]);
    }

    #[test]
    fn special_days_apply_per_variant() {
        let conn = test_fixtures::db();
        // Thursday 24 December, in group 1: bus 5 runs the Sunday timetable,
        // the tram too, trolleybus 3 doesn't run.
        let viru = stop_timetable(&conn, "10001-1", HOLIDAY_GROUP_1, 4).unwrap();
        assert_eq!(minutes(&viru, &bus("5")), [540, 1300, 1430]);
        assert_eq!(minutes(&viru, &RouteType::Tram("T1".into())), [610]);
        assert!(minutes(&viru, &RouteType::Trol("3".into())).is_empty());
        // Bus 9 has no special days, so it runs as on any Thursday.
        assert_eq!(minutes(&viru, &bus("9")), [600, 615, 660, 675]);
    }

    #[test]
    fn a_loop_passes_its_first_stop_twice() {
        let conn = test_fixtures::db();
        let viru = stop_timetable(&conn, "10001-1", WEDNESDAY, 3).unwrap();
        assert_eq!(minutes(&viru, &bus("9")), [600, 615, 660, 675]);
    }

    #[test]
    fn times_after_midnight_belong_to_the_service_day() {
        let conn = test_fixtures::db();
        // Bus 5 arrives at Kadriorg at 492, 522, 914 and, after midnight,
        // 1444; its return variant leaves from there at 600 and 660.
        let kadriorg = stop_timetable(&conn, "10011-1", WEDNESDAY, 3).unwrap();
        assert_eq!(
            minutes(&kadriorg, &bus("5")),
            [492, 522, 600, 660, 914, 1444]
        );
    }

    #[test]
    fn the_night_befores_runs_after_midnight_come_a_day_earlier() {
        let conn = test_fixtures::db();
        // 00:01 on Wednesday: Tuesday's 1444 is still to come, at 4.
        let kadriorg = service_timetable(&conn, "10011-1", WEDNESDAY, 3, 1).unwrap();
        assert_eq!(
            minutes(&kadriorg, &bus("5")),
            [4, 492, 522, 600, 660, 914, 1444]
        );
        let at = |minute: u32| {
            kadriorg
                .iter()
                .find(|entry| entry.route_type == bus("5") && entry.minute == minute)
                .unwrap()
        };
        // Tuesday's run is the same trip as Wednesday's, at the same stop.
        assert_eq!(at(4).trip, at(1444).trip);
        assert_eq!(at(4).destination_name, at(1444).destination_name);
    }

    #[test]
    fn later_in_the_day_the_night_before_is_left_out() {
        let conn = test_fixtures::db();
        assert_eq!(
            service_timetable(&conn, "10011-1", WEDNESDAY, 3, 12 * 60).unwrap(),
            stop_timetable(&conn, "10011-1", WEDNESDAY, 3).unwrap()
        );
    }

    #[test]
    fn a_run_on_both_days_at_the_same_minute_keeps_the_night_befores() {
        let entry = |route_type: RouteType, minute: u32, trip_id: i64| TimetableEntry {
            route_type,
            minute,
            destination_name: String::new(),
            to_depot: false,
            trip: TripRef { trip_id, seq: 0 },
        };
        // Wednesday's own 04:05 and Tuesday's 28:05 on bus 5, and a tram at
        // the same minute that only Wednesday has.
        let today = vec![
            entry(bus("5"), 245, 1),
            entry(RouteType::Tram("T1".into()), 245, 2),
            entry(bus("5"), 300, 3),
        ];
        let night_before = vec![entry(bus("5"), MINUTES_PER_DAY + 245, 9)];

        let merged = merge_night_before(today, night_before);
        let trips: Vec<(u32, i64)> = merged
            .iter()
            .map(|entry| (entry.minute, entry.trip.trip_id))
            .collect();
        assert_eq!(trips, [(245, 9), (245, 2), (300, 3)]);
    }

    #[test]
    fn search_lists_no_depot_only_route_but_keeps_its_stop() {
        let conn = test_fixtures::db();
        let stops = search_stops(&conn).unwrap();
        let find = |id: &str| stops.iter().find(|stop| stop.stop_id == id).unwrap();
        // Only the depot's own stop, served by a depot-only line: found, no badges.
        assert!(find("10012-1").routes.is_empty());
        // Viru also has bus 5 going to Kadriorg, which runs normally there.
        assert!(find("10001-1").routes.contains(&bus("5")));
    }

    #[test]
    fn the_previous_weekday_wraps_from_monday_to_sunday() {
        assert_eq!(previous_weekday(1), 7);
        assert_eq!(previous_weekday(4), 3);
        assert_eq!(previous_weekday(7), 6);
    }

    // --- trips --------------------------------------------------------------

    /// The stops of the trip at `stop_id` at `minute` on Wednesday.
    fn trip_at(conn: &Connection, stop_id: &str, minute: u32) -> (TripRef, Vec<TripStop>) {
        let entry = stop_timetable(conn, stop_id, WEDNESDAY, 3)
            .unwrap()
            .into_iter()
            .find(|entry| entry.minute == minute)
            .unwrap();
        (entry.trip, trip_stops(conn, entry.trip.trip_id).unwrap())
    }

    fn names_and_minutes(stops: &[TripStop]) -> Vec<(&str, u32)> {
        stops
            .iter()
            .map(|stop| (stop.name.as_str(), stop.minute))
            .collect()
    }

    #[test]
    fn a_trip_lists_its_stops_in_order() {
        let conn = test_fixtures::db();
        let (trip, stops) = trip_at(&conn, "10001-1", 480);
        assert_eq!(trip.seq, 0);
        assert_eq!(
            names_and_minutes(&stops),
            [
                ("Viru", 480),
                ("Kaubamaja", 482),
                ("Linnahall", 487),
                ("Kadriorg", 492)
            ]
        );

        // From Kaubamaja the same trip is found, one stop in.
        let (later, _) = trip_at(&conn, "10002-1", 482);
        assert_eq!(later, TripRef { seq: 1, ..trip });
    }

    #[test]
    fn a_trip_past_midnight_keeps_counting() {
        let conn = test_fixtures::db();
        let (_, stops) = trip_at(&conn, "10001-1", 1430);
        assert_eq!(stops.last().unwrap().minute, 1444);
    }

    #[test]
    fn a_loop_trip_starts_and_ends_at_the_same_stop() {
        let conn = test_fixtures::db();
        let (start, stops) = trip_at(&conn, "10001-1", 600);
        let (end, _) = trip_at(&conn, "10001-1", 615);
        assert_eq!(start.trip_id, end.trip_id);
        assert_eq!((start.seq, end.seq), (0, 3));
        let ids: Vec<&str> = stops.iter().map(|stop| stop.stop_id.as_str()).collect();
        assert_eq!(ids, ["10001-1", "10013-1", "10014-1", "10001-1"]);
    }

    #[test]
    fn a_stop_missing_from_the_stops_feed_has_no_name() {
        let mut conn = test_fixtures::db();
        replace_feed(&mut conn, Feed::Stops, |_| Ok(())).unwrap();
        let entry = stop_timetable(&conn, "10001-1", WEDNESDAY, 3)
            .unwrap()
            .remove(0);
        let stops = trip_stops(&conn, entry.trip.trip_id).unwrap();
        assert!(!stops.is_empty());
        assert!(stops.iter().all(|stop| stop.name.is_empty()));
    }

    #[test]
    fn depot_destinations_come_from_depot_runs_only() {
        let conn = test_fixtures::db();
        assert_eq!(
            depot_destinations(&conn).unwrap(),
            HashSet::from(["Pärnu mnt depoo".to_string()])
        );
    }

    // --- imports and the schema ------------------------------------------

    #[test]
    fn imports_record_when_they_ran() {
        let conn = test_fixtures::db();
        let now = Utc::now();
        for feed in [Feed::Stops, Feed::Routes] {
            let cached_at = cached_at(&conn, feed).unwrap().expect("imported");
            assert!((now - cached_at).num_seconds().abs() < 60);
        }
        let empty = open_in_memory().unwrap();
        assert_eq!(cached_at(&empty, Feed::Stops).unwrap(), None);
    }

    #[test]
    fn a_failed_import_keeps_the_previous_data() {
        let mut conn = test_fixtures::db();
        let before = cached_at(&conn, Feed::Routes).unwrap();

        let result = replace_feed(&mut conn, Feed::Routes, |tx| {
            tx.execute("INSERT INTO trips VALUES (999999, 1, 127, 0, 0)", [])?;
            Err(rusqlite::Error::InvalidQuery)
        });
        assert!(result.is_err());

        assert_eq!(cached_at(&conn, Feed::Routes).unwrap(), before);
        let viru = stop_timetable(&conn, "10001-1", WEDNESDAY, 3).unwrap();
        assert!(!viru.is_empty(), "the old routes are still there");
    }

    #[test]
    fn replacing_a_feed_leaves_the_other_alone() {
        let mut conn = test_fixtures::db();
        replace_feed(&mut conn, Feed::Stops, |_| Ok(())).unwrap();

        assert!(
            stops_near(&conn, CENTER.0, CENTER.1, 150.0, ShownTransport::default())
                .unwrap()
                .is_empty()
        );
        assert!(
            !stop_timetable(&conn, "10001-1", WEDNESDAY, 3)
                .unwrap()
                .is_empty()
        );
    }

    /// What the stops and routes refreshes do on the first start.
    #[test]
    fn a_new_database_can_be_opened_twice_at_once() {
        let dir = std::env::temp_dir().join(format!(
            "tasku_peatus_db_open_at_once_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // It's a race, so one round can pass by luck.
        for round in 0..50 {
            let path = dir.join(format!("{round}.sqlite"));
            let barrier = std::sync::Barrier::new(2);
            std::thread::scope(|scope| {
                let opens = [(); 2].map(|()| {
                    scope.spawn(|| {
                        barrier.wait();
                        open(&path).map(|_| ())
                    })
                });
                for opened in opens {
                    assert_eq!(opened.join().unwrap(), Ok(()), "round {round}");
                }
            });
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reader_sees_imported_data_but_never_creates_a_file() {
        let dir = std::env::temp_dir().join(format!("tasku_db_reader_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("timetables.sqlite");

        assert!(open_reader(&file).is_err());
        assert!(!file.exists());

        let mut conn = open(&file).unwrap();
        replace_feed(&mut conn, Feed::Stops, |_| Ok(())).unwrap();
        let reader = open_reader(&file).unwrap();
        assert!(cached_at(&reader, Feed::Stops).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_1_database_is_migrated_keeping_its_data() {
        let dir = std::env::temp_dir().join(format!("tasku_db_migrate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("timetables.sqlite");

        // Version 1 was version 2 without stop_sisters.
        let imported_at = {
            let mut conn = open(&file).unwrap();
            crate::utils::transit::parsers::stops::import_stops(
                &mut conn,
                include_str!("../../../testdata/stops.txt").to_string(),
            )
            .unwrap();
            crate::utils::transit::parsers::routes::import_routes(
                &mut conn,
                include_str!("../../../testdata/routes.txt").to_string(),
            )
            .unwrap();
            conn.execute_batch(
                "DROP TABLE stop_sisters; DROP TABLE notices;
                 ALTER TABLE meta DROP COLUMN server_modified",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
            cached_at(&conn, Feed::Routes).unwrap()
        };
        assert!(imported_at.is_some());

        let conn = open(&file).unwrap();
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        // The feeds are kept, but not known to be the server's newest.
        assert_eq!(cached_at(&conn, Feed::Routes).unwrap(), imported_at);
        assert_eq!(server_modified(&conn, Feed::Routes).unwrap(), None);
        assert!(
            !stop_timetable(&conn, "10001-1", WEDNESDAY, 3)
                .unwrap()
                .is_empty()
        );
        // And the new table is filled from them.
        let viru = stops_by_id(&conn, &["10001-1".to_string()], None).unwrap();
        assert_eq!(viru[0].sister_id.as_deref(), Some("10001-2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_3_database_moves_its_saved_feeds_into_notices() {
        let dir = std::env::temp_dir().join(format!("tasku_db_notices_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("timetables.sqlite");

        // Version 3 kept the feeds whole in notice_feeds.
        let imported_at = {
            let mut conn = open(&file).unwrap();
            replace_feed(&mut conn, Feed::Stops, |_| Ok(())).unwrap();
            conn.execute_batch(&format!(
                "DROP TABLE notices; ALTER TABLE meta DROP COLUMN server_modified; {NOTICE_FEEDS}"
            ))
            .unwrap();
            conn.execute(
                "INSERT INTO notice_feeds (feed, body, fetched_at) VALUES
                     ('announcements', ?1, 1000), ('interruptions', '[]', 1000)",
                [r#"[{"transport":"Buss","routes":"5","title":"Uus","info":"<p>x</p>"}]"#],
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 3).unwrap();
            cached_at(&conn, Feed::Stops).unwrap()
        };
        assert_eq!(upgrade(&file).unwrap(), Upgrade::Silent);

        let conn = open(&file).unwrap();
        assert_eq!(cached_at(&conn, Feed::Stops).unwrap(), imported_at);
        let stored = stored_notices(&conn).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].feed, NoticeFeed::Announcements);
        assert_eq!(stored[0].last_listed.timestamp(), 1000);
        assert!(stored[0].listed && !stored[0].read);
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'notice_feeds'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn entry(key: &str) -> NoticeEntry {
        NoticeEntry {
            key: key.to_string(),
            feed: NoticeFeed::Announcements,
            raw: "{}".to_string(),
        }
    }

    fn keys(conn: &Connection) -> Vec<String> {
        let mut keys: Vec<String> = stored_notices(conn)
            .unwrap()
            .into_iter()
            .map(|notice| notice.key)
            .collect();
        keys.sort();
        keys
    }

    fn day(days: i64, hours: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
            + chrono::TimeDelta::days(days)
            + chrono::TimeDelta::hours(hours)
    }

    #[test]
    fn notices_the_site_drops_are_kept_for_a_week_and_two_misses() {
        let mut conn = open_in_memory().unwrap();
        record_notices(&mut conn, &[entry("a"), entry("b")], day(0, 0)).unwrap();

        // b is dropped: kept, as an earlier one.
        record_notices(&mut conn, &[entry("a")], day(0, 1)).unwrap();
        let b = stored_notices(&conn)
            .unwrap()
            .into_iter()
            .find(|notice| notice.key == "b")
            .unwrap();
        assert!(!b.listed);
        // Downloads within hours of each other are one miss.
        record_notices(&mut conn, &[entry("a")], day(0, 2)).unwrap();
        let b = stored_notices(&conn)
            .unwrap()
            .into_iter()
            .find(|notice| notice.key == "b")
            .unwrap();
        assert_eq!(
            b,
            StoredNotice {
                listed: false,
                ..b.clone()
            }
        );
        // Missed twice, but not yet a week: kept.
        record_notices(&mut conn, &[entry("a")], day(6, 0)).unwrap();
        assert_eq!(keys(&conn), ["a", "b"]);
        // A week on, the next download deletes it.
        assert_eq!(
            record_notices(&mut conn, &[entry("a")], day(8, 0)).unwrap(),
            1
        );
        assert_eq!(keys(&conn), ["a"]);
    }

    #[test]
    fn one_empty_download_after_a_long_gap_deletes_nothing() {
        let mut conn = open_in_memory().unwrap();
        record_notices(&mut conn, &[entry("a")], day(0, 0)).unwrap();
        // Two weeks later the site briefly answers with nothing.
        assert_eq!(record_notices(&mut conn, &[], day(14, 0)).unwrap(), 0);
        assert_eq!(record_notices(&mut conn, &[], day(14, 1)).unwrap(), 0);
        // Then lists it again, which starts the count over.
        record_notices(&mut conn, &[entry("a")], day(14, 2)).unwrap();
        assert_eq!(record_notices(&mut conn, &[], day(30, 0)).unwrap(), 0);
        assert_eq!(keys(&conn), ["a"]);
    }

    #[test]
    fn read_notices_stay_read_when_downloaded_again() {
        let mut conn = open_in_memory().unwrap();
        record_notices(&mut conn, &[entry("a"), entry("b")], day(0, 0)).unwrap();
        mark_notices_read(&mut conn, &["a".to_string()]).unwrap();
        record_notices(&mut conn, &[entry("b"), entry("a")], day(1, 0)).unwrap();
        let read: Vec<(String, bool, i64)> = stored_notices(&conn)
            .unwrap()
            .into_iter()
            .map(|notice| (notice.key, notice.read, notice.feed_order))
            .collect();
        assert!(read.contains(&("a".to_string(), true, 1)));
        assert!(read.contains(&("b".to_string(), false, 0)));
    }

    #[test]
    fn rebuilding_the_timetables_keeps_the_notices() {
        let dir =
            std::env::temp_dir().join(format!("tasku_db_keep_notices_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("timetables.sqlite");
        {
            let mut conn = open(&file).unwrap();
            record_notices(&mut conn, &[entry("a")], day(0, 0)).unwrap();
            mark_notices_read(&mut conn, &["a".to_string()]).unwrap();
        }
        rebuild(&file).unwrap();
        let conn = open(&file).unwrap();
        assert!(stored_notices(&conn).unwrap()[0].read);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn nothing(_: &Transaction) -> rusqlite::Result<()> {
        Ok(())
    }

    #[test]
    fn every_old_version_has_a_step() {
        assert_eq!(MIGRATIONS.len(), SCHEMA_VERSION as usize - 1);
    }

    #[test]
    fn the_steps_from_a_version_decide_what_the_user_is_asked() {
        // Versions 2, 3 and 4 after 1: kept, left blank, kept.
        let steps = [
            Step::Keep(nothing),
            Step::Blank(nothing),
            Step::Keep(nothing),
        ];
        assert_eq!(upgrade_for(0, &steps), Upgrade::Silent, "new");
        assert_eq!(upgrade_for(4, &steps), Upgrade::Silent, "current");
        assert_eq!(upgrade_for(3, &steps), Upgrade::Silent, "only kept data");
        assert_eq!(upgrade_for(2, &steps), Upgrade::Blank { version: 2 });
        assert_eq!(upgrade_for(1, &steps), Upgrade::Blank { version: 1 });
        assert_eq!(
            upgrade_for(5, &steps),
            Upgrade::Rebuild { version: 5 },
            "newer"
        );

        // A rebuild on the way wins over a blank.
        let steps = [Step::Blank(nothing), Step::Rebuild, Step::Keep(nothing)];
        assert_eq!(upgrade_for(1, &steps), Upgrade::Rebuild { version: 1 });
        assert_eq!(upgrade_for(2, &steps), Upgrade::Rebuild { version: 2 });
        assert_eq!(upgrade_for(3, &steps), Upgrade::Silent);
    }

    #[test]
    fn nearby_stops_without_a_shown_kind_of_transport_are_left_out() {
        let conn = test_fixtures::db();
        let near = |transport| -> Vec<String> {
            stops_near(&conn, CENTER.0, CENTER.1, 350.0, transport)
                .unwrap()
                .into_iter()
                .map(|stop| stop.stop_id)
                .collect()
        };
        let only = |trams, buses| ShownTransport {
            trams,
            buses,
            trolleybuses: false,
        };
        let all = near(ShownTransport::default());
        let (trams, buses) = (near(only(true, false)), near(only(false, true)));
        assert!(!trams.is_empty() && !buses.is_empty());
        assert!(trams.len() < all.len() || buses.len() < all.len());
        assert!(trams.iter().chain(&buses).all(|id| all.contains(id)));
        assert!(near(only(false, false)).is_empty());
    }

    #[test]
    fn rebuilding_empties_the_database_into_the_current_schema() {
        let dir = std::env::temp_dir().join(format!("tasku_db_empty_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("timetables.sqlite");
        {
            let mut conn = open(&file).unwrap();
            replace_feed(&mut conn, Feed::Stops, |_| Ok(())).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
        }

        rebuild(&file).unwrap();

        let conn = open(&file).unwrap();
        assert_eq!(cached_at(&conn, Feed::Stops).unwrap(), None);
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_schema_version_is_rebuilt_empty() {
        let dir = std::env::temp_dir().join(format!("tasku_db_schema_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("timetables.sqlite");

        {
            let mut conn = open(&file).unwrap();
            replace_feed(&mut conn, Feed::Stops, |_| Ok(())).unwrap();
            assert!(cached_at(&conn, Feed::Stops).unwrap().is_some());
            conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .unwrap();
        }

        let conn = open(&file).unwrap();
        assert_eq!(cached_at(&conn, Feed::Stops).unwrap(), None);
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
