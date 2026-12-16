use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use chrono::Utc;
use freya::{
    prelude::*,
    radio::{Radio, RadioSliceMut},
};
use rusqlite::Connection;
use smol::stream::StreamExt;

use crate::{
    components::ServiceClock,
    launch_config::{
        Data, DataChannel, RebuildAnswer, RebuildRequest, TimetableDownload, ms_since_start,
    },
    location::distance_meters,
    utils::{
        preferences::app_cache_dir,
        search::SearchIndex,
        settings::NearbyFilter,
        transit::{
            FindClosest, StopTimetables,
            cache::{Freshness, LoadError, Refreshed},
            db::{self, TimetableEntry, Upgrade},
            parsers::{routes::refresh_routes, stops::StopRadius, stops::refresh_stops},
        },
    },
};

/// How long to wait before trying again when the timetables could not be
/// loaded from either the server or the database.
const TIMETABLE_RETRY_INTERVAL: Duration = Duration::from_secs(10);

/// How soon after the last check for newer timetables the app coming to the
/// front checks again, so that pulling down the notification shade or
/// answering a dialog doesn't.
const RECHECK_AFTER_SECONDS: i64 = 60;

/// How much further each step of the search for the closest stops reaches, and
/// how long it stays on screen.
const FIND_CLOSEST_STEP_METERS: f64 = 100.0;
const FIND_CLOSEST_STEP_INTERVAL: Duration = Duration::from_millis(100);

/// Where the search for the closest stops gives up.
pub const FIND_CLOSEST_MAX_METERS: f64 = 5_000.0;

/// Loaded stop timetables kept before the ones out of range are dropped.
const MAX_CACHED_TIMETABLES: usize = 64;

/// The cache files of the versions before the database. Deleted once, so they
/// don't sit in the cache directory for good.
const OLD_CACHE_FILES: [&str; 4] = [
    "stops.dat",
    "stops_last_modified.dat",
    "routes.dat",
    "routes_last_modified.dat",
];

type Location = (f64, f64);

/// Which stops around the user to list.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct NearbySearch {
    filter: NearbyFilter,
    /// How far to look when there are none within the filter's distance.
    wider: Option<f64>,
}

impl NearbySearch {
    fn new(filter: NearbyFilter, find: FindClosest) -> Self {
        let wider = match find {
            FindClosest::Found { radius } => Some(radius),
            _ => None,
        };
        Self { filter, wider }
    }
}

/// What a lookup is for: the user's location, if known, the service day and
/// the favourites and the opened search results, and which stops around the user
/// to list. A lookup is repeated only when one of them changes.
#[derive(Clone, PartialEq, Debug)]
struct LookupKey {
    location: Option<Location>,
    search: NearbySearch,
    day: u32,
    favourites: Vec<String>,
    opened: Vec<String>,
}

/// The nearby stops at one location and the favourite stops, with the
/// timetables of those that were not loaded yet.
struct Lookup {
    location: Option<Location>,
    search: NearbySearch,
    /// Whether the nearby stops are from the wider search.
    widened: bool,
    favourites: Vec<String>,
    opened: Vec<String>,
    clock: ServiceClock,
    nearby: Vec<StopRadius>,
    favourite_stops: Vec<StopRadius>,
    opened_stops: Vec<StopRadius>,
    new_timetables: Vec<(String, Vec<TimetableEntry>)>,
}

impl Lookup {
    fn key(&self) -> LookupKey {
        LookupKey {
            location: self.location,
            search: self.search,
            day: self.clock.today,
            favourites: self.favourites.clone(),
            opened: self.opened.clone(),
        }
    }
}

/// Finds the stops around `location`, if known, that `search` asks for, and the
/// `favourites` and `opened` search results wherever they are, and loads the
/// timetables of those not in `loaded`, for the service day in `clock`.
/// Blocking.
fn look_up(
    conn: &Connection,
    location: Option<Location>,
    search: NearbySearch,
    favourites: &[String],
    opened: &[String],
    clock: ServiceClock,
    loaded: &HashSet<String>,
) -> rusqlite::Result<Lookup> {
    let NearbySearch { filter, wider } = search;
    let stops_within = |radius| match location {
        Some((lat, lon)) => db::stops_near(conn, lat, lon, radius, filter.transport),
        None => Ok(Vec::new()),
    };
    let mut nearby = stops_within(filter.distance.meters())?;
    let mut widened = false;
    if let (true, Some(radius)) = (nearby.is_empty(), wider) {
        nearby = stops_within(radius)?;
        widened = true;
    }
    // With only one stop in range, its sister across the road is shown too,
    // out of range or not, so both directions are there. It is the farther
    // of the two, so it goes last.
    if let [stop] = nearby.as_slice()
        && let Some(sister) = stop.sister_id.clone()
    {
        nearby.extend(db::stops_by_id(conn, &[sister], location)?);
    }
    let favourite_stops = db::stops_by_id(conn, favourites, location)?;
    let opened_stops = db::stops_by_id(conn, opened, location)?;
    let mut new_timetables: Vec<(String, Vec<TimetableEntry>)> = Vec::new();
    for stop in nearby.iter().chain(&favourite_stops).chain(&opened_stops) {
        if !loaded.contains(&stop.stop_id)
            && !new_timetables.iter().any(|(id, _)| id == &stop.stop_id)
        {
            let timetable = db::service_timetable(
                conn,
                &stop.stop_id,
                clock.today,
                clock.weekday,
                clock.now_minutes,
            )?;
            new_timetables.push((stop.stop_id.clone(), timetable));
        }
    }
    Ok(Lookup {
        location,
        search,
        widened,
        favourites: favourites.to_vec(),
        opened: opened.to_vec(),
        clock,
        nearby,
        favourite_stops,
        opened_stops,
        new_timetables,
    })
}

/// The next radius, after `radius`, to look for the closest stops in.
pub fn wider_radius(radius: f64) -> f64 {
    ((radius / FIND_CLOSEST_STEP_METERS).floor() + 1.0) * FIND_CLOSEST_STEP_METERS
}

/// What `lookup` leaves of the search for the closest stops.
fn find_closest_after(find: FindClosest, lookup: &Lookup) -> FindClosest {
    let Some(location) = lookup.location else {
        return FindClosest::Idle;
    };
    let is_empty = lookup.nearby.is_empty();
    let is_over = match find {
        FindClosest::Idle | FindClosest::Searching { .. } => !is_empty,
        FindClosest::Found { radius } if is_empty => {
            // Not if the lookup is from before the stops were found.
            let out_of_reach = lookup.search.wider == Some(radius);
            let next = wider_radius(radius);
            if out_of_reach && next <= FIND_CLOSEST_MAX_METERS {
                return FindClosest::Searching { radius: next };
            }
            out_of_reach
        }
        FindClosest::Found { .. } => !lookup.widened,
        FindClosest::NotFound { from, filter } => {
            !is_empty
                || filter != lookup.search.filter
                || distance_meters(from.0, from.1, location.0, location.1)
                    > FIND_CLOSEST_STEP_METERS
        }
    };
    if is_over { FindClosest::Idle } else { find }
}

fn sorted_ids(stops: &[StopRadius]) -> Vec<String> {
    let mut ids: Vec<String> = stops.iter().map(|stop| stop.stop_id.clone()).collect();
    ids.sort();
    ids
}

fn describe(stop: &StopRadius) -> String {
    match stop.distance {
        Some(distance) => format!("{} ({}, {distance} m)", stop.name, stop.stop_id),
        None => format!("{} ({})", stop.name, stop.stop_id),
    }
}

/// The stop ids whose timetables for `clock`'s day are already loaded.
fn loaded_stops(timetables: &StopTimetables, clock: ServiceClock) -> HashSet<String> {
    if timetables.day == clock.today {
        timetables.stops.keys().cloned().collect()
    } else {
        HashSet::new()
    }
}

/// The app state a lookup updates, and what the lookups share.
#[derive(Clone)]
struct NearbyState {
    stops_radius: RadioSliceMut<Data, Vec<StopRadius>, DataChannel>,
    favourite_stops: RadioSliceMut<Data, Vec<StopRadius>, DataChannel>,
    opened_stops: RadioSliceMut<Data, Vec<StopRadius>, DataChannel>,
    timetables: RadioSliceMut<Data, StopTimetables, DataChannel>,
    nearby_looked_up: RadioSliceMut<Data, bool, DataChannel>,
    find_closest: RadioSliceMut<Data, FindClosest, DataChannel>,
    /// What the last lookup started was for, so the per-second tick doesn't
    /// repeat it.
    last: Rc<RefCell<Option<LookupKey>>>,
    /// Lookups can finish out of order; only the latest one is published.
    latest: Arc<AtomicU64>,
    /// A lookup that finished before the timetables were ready. It read the
    /// database before the freshness check, so it is published only if that
    /// check changed nothing.
    pending: Rc<RefCell<Option<Lookup>>>,
    /// Epoch seconds of the last check for newer timetables. Wall clock time:
    /// a monotonic clock stands still while the phone sleeps.
    checked_at: Rc<Cell<i64>>,
}

impl NearbyState {
    /// Publishes a lookup: the timetables first, so the stops show with them.
    fn apply(&mut self, lookup: Lookup) {
        *self.last.borrow_mut() = Some(lookup.key());
        let find = *self.find_closest.peek();
        let find = find_closest_after(find, &lookup);
        let Lookup {
            location,
            favourites,
            clock,
            nearby,
            favourite_stops,
            opened_stops,
            new_timetables,
            ..
        } = lookup;
        if !new_timetables.is_empty() || self.timetables.peek().day != clock.today {
            let mut timetables = self.timetables.write();
            if timetables.day != clock.today {
                if timetables.day != 0 {
                    log::info!(
                        "Service day changed from day {} to {} (weekday {})",
                        timetables.day,
                        clock.today,
                        clock.weekday
                    );
                }
                timetables.day = clock.today;
                timetables.stops.clear();
            }
            if timetables.stops.len() + new_timetables.len() > MAX_CACHED_TIMETABLES {
                timetables.stops.retain(|stop_id, _| {
                    nearby
                        .iter()
                        .chain(&favourite_stops)
                        .chain(&opened_stops)
                        .any(|stop| &stop.stop_id == stop_id)
                });
            }
            timetables.stops.extend(new_timetables);
        }
        // Logged when the set of stops changes, not on every distance change.
        if sorted_ids(&self.favourite_stops.peek()) != sorted_ids(&favourite_stops) {
            let missing: Vec<&str> = favourites
                .iter()
                .filter(|id| !favourite_stops.iter().any(|stop| &stop.stop_id == *id))
                .map(String::as_str)
                .collect();
            if !missing.is_empty() {
                log::warn!(
                    "Favourites not in the stops feed, not shown: {}",
                    missing.join(", ")
                );
            }
        }
        self.favourite_stops.set_if_modified(favourite_stops);
        self.opened_stops.set_if_modified(opened_stops);
        if sorted_ids(&self.stops_radius.peek()) != sorted_ids(&nearby) {
            let names: Vec<String> = nearby.iter().map(describe).collect();
            log::info!(
                "Nearby stops: {}",
                if names.is_empty() {
                    "none".to_string()
                } else {
                    names.join(", ")
                }
            );
        }
        self.nearby_looked_up.set_if_modified(location.is_some());
        self.find_closest.set_if_modified(find);
        self.stops_radius.set_if_modified(nearby);
    }
}

pub fn use_stops(radio: &Radio<Data, DataChannel>) {
    let state = NearbyState {
        stops_radius: radio.slice_mut(DataChannel::StopsRadiusUpdate, |s| {
            &mut s.transit_data.stops_radius
        }),
        favourite_stops: radio.slice_mut(DataChannel::FavouritesUpdate, |s| {
            &mut s.transit_data.favourite_stops
        }),
        opened_stops: radio.slice_mut(DataChannel::SearchUpdate, |s| {
            &mut s.transit_data.opened_stops
        }),
        timetables: radio.slice_mut(DataChannel::TimetablesUpdate, |s| {
            &mut s.transit_data.timetables
        }),
        nearby_looked_up: radio.slice_mut(DataChannel::StopsRadiusUpdate, |s| {
            &mut s.transit_data.nearby_looked_up
        }),
        find_closest: radio.slice_mut(DataChannel::StopsRadiusUpdate, |s| {
            &mut s.transit_data.find_closest
        }),
        last: use_hook(|| Rc::new(RefCell::new(None))),
        latest: use_hook(|| Arc::new(AtomicU64::new(0))),
        pending: use_hook(|| Rc::new(RefCell::new(None))),
        checked_at: use_hook(|| Rc::new(Cell::new(0))),
    };
    use_timetable_database(radio, state.clone());
    use_timetable_recheck(radio, state.clone());
    use_stops_nearby(radio, state.clone());
    use_find_closest(radio, state);
}

/// Brings both feeds up to date, or with `force` downloads them whether or not
/// there are newer ones. Independent downloads, so they run
/// concurrently rather than as two network round trips in a row.
async fn refresh_feeds(
    db_path: &Path,
    force: bool,
) -> (Result<Refreshed, LoadError>, Result<Refreshed, LoadError>) {
    smol::future::zip(
        refresh_stops(db_path.to_path_buf(), force),
        refresh_routes(db_path.to_path_buf(), force),
    )
    .await
}

/// What the offline prompt needs to know about the timetables.
#[derive(Clone)]
struct Warnings {
    offline: RadioSliceMut<Data, bool, DataChannel>,
    unconfirmed: RadioSliceMut<Data, bool, DataChannel>,
}

impl Warnings {
    fn new(radio: &Radio<Data, DataChannel>) -> Self {
        Self {
            offline: radio.slice_mut(DataChannel::OfflineUpdate, |s| &mut s.offline),
            unconfirmed: radio
                .slice_mut(DataChannel::OfflineUpdate, |s| &mut s.timetable_unconfirmed),
        }
    }

    /// Takes in how a refresh of both feeds went. A server that can't be
    /// reached counts as offline right away, so the outdated warning doesn't
    /// flash up before the live departures fail too. Only they clear it.
    fn update(&mut self, stops: Refreshed, routes: Refreshed) {
        let freshness = stops.freshness.max(routes.freshness);
        if freshness == Freshness::Offline {
            self.offline.set_if_modified(true);
        }
        self.unconfirmed
            .set_if_modified(freshness != Freshness::Current);
    }
}

/// Whether to check for newer timetables again while the app is in front.
fn recheck_due(now: i64, checked_at: i64, back_online: bool, unconfirmed: bool) -> bool {
    // Outside the range also when the clock was set back.
    !(0..RECHECK_AFTER_SECONDS).contains(&(now - checked_at)) || (back_online && unconfirmed)
}

/// Checks for newer timetables when the app comes back to the front, and when
/// it is online again after a check that failed, and downloads them when the
/// user asks for it on the settings page. Going on or offline later than
/// [`RECHECK_AFTER_SECONDS`] checks too, which does no harm. The timetables
/// shown stay up meanwhile and are replaced in one step if there are newer ones.
fn use_timetable_recheck(radio: &Radio<Data, DataChannel>, state: NearbyState) {
    let ready = radio.slice(DataChannel::StopsUpdate, |s| {
        &s.transit_data.timetable_ready
    });
    let depot_destinations = radio.slice_mut(DataChannel::StopsUpdate, |s| {
        &mut s.transit_data.depot_destinations
    });
    let search_index = radio.slice_mut(DataChannel::SearchUpdate, |s| {
        &mut s.transit_data.search_index
    });
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    let filter = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.nearby);
    let favourites = radio.slice(DataChannel::FavouritesUpdate, |s| &s.favourites);
    let opened = radio.slice(DataChannel::SearchUpdate, |s| &s.opened_stops);
    let warnings = Warnings::new(radio);
    let download = radio.slice_mut(DataChannel::TimetableDownloadUpdate, |s| {
        &mut s.timetable_download
    });
    let focused = use_hook(|| Platform::get().current_window().is_app_focused);
    let was_offline = use_hook(|| Rc::new(Cell::new(false)));

    use_side_effect(move || {
        let is_focused = *focused.read();
        let is_ready = *ready.read();
        let is_offline = *warnings.offline.read();
        let back_online = was_offline.replace(is_offline) && !is_offline;
        let now = Utc::now().timestamp();
        let requested = *download.read() == TimetableDownload::Requested;
        let due = is_focused
            && recheck_due(
                now,
                state.checked_at.get(),
                back_online,
                *warnings.unconfirmed.peek(),
            );
        if !is_ready || !(requested || due) {
            return;
        }
        state.checked_at.set(now);
        let mut download = download.clone();
        if requested {
            download.set(TimetableDownload::Running);
        } else {
            log::info!("Checking for newer timetables again");
        }

        let mut state = state.clone();
        let mut warnings = warnings.clone();
        let mut depot_destinations = depot_destinations.clone();
        let mut search_index = search_index.clone();
        let location = location.clone();
        let filter = filter.clone();
        let favourites = favourites.clone();
        let opened = opened.clone();
        spawn(async move {
            let db_path = db::path();
            let (stops, routes) = refresh_feeds(&db_path, requested).await;
            let imported = [&stops, &routes]
                .iter()
                .any(|feed| feed.as_ref().is_ok_and(|feed| feed.imported));
            let downloaded = [&stops, &routes]
                .iter()
                .all(|feed| feed.as_ref().is_ok_and(|feed| feed.imported));
            match (stops, routes) {
                (Ok(stops), Ok(routes)) => warnings.update(stops, routes),
                (stops, routes) => {
                    let error = stops.err().or(routes.err()).unwrap();
                    log::error!("Error checking for newer timetables: {error}");
                    warnings.unconfirmed.set_if_modified(true);
                }
            }
            // Once the new timetables show, if there are any.
            let mut finish = move || {
                if requested {
                    download.set(if downloaded {
                        TimetableDownload::Idle
                    } else {
                        TimetableDownload::Failed
                    });
                }
            };
            if !imported {
                finish();
                return;
            }

            let current = *location.peek();
            let current_find = *state.find_closest.peek();
            let current_search = NearbySearch::new(*filter.peek(), current_find);
            let current_favourites = favourites.peek().clone();
            let current_opened = opened.peek().clone();
            let clock = ServiceClock::now();
            let has_search_index = search_index.peek().is_some();
            let read = blocking::unblock(move || -> Result<_, LoadError> {
                let conn = db::open_reader(&db_path)?;
                let depots = db::depot_destinations(&conn)?;
                let index = if has_search_index {
                    Some(Arc::new(SearchIndex::new(db::search_stops(&conn)?)))
                } else {
                    None
                };
                // Nothing counts as loaded: it was read from the old data.
                let lookup = look_up(
                    &conn,
                    current,
                    current_search,
                    &current_favourites,
                    &current_opened,
                    clock,
                    &HashSet::new(),
                )?;
                Ok((depots, index, lookup))
            })
            .await;

            // A lookup still running read the old data, or skipped stops
            // whose old timetables were loaded: don't publish it.
            state.latest.fetch_add(1, Ordering::Relaxed);
            // No await from here on, so no render sees the stops without
            // their timetables.
            state.timetables.write().stops.clear();
            match read {
                Ok((depots, index, lookup)) => {
                    *depot_destinations.write() = depots;
                    if index.is_some() {
                        search_index.set(index);
                    }
                    state.apply(lookup);
                    log::info!("Showing the newer timetables");
                }
                Err(e) => {
                    log::error!("Error reading the newer timetables: {e}");
                    // Looked up again on the next tick.
                    *state.last.borrow_mut() = None;
                }
            }
            finish();
        });
    });
}

/// Brings both feeds in the database up to date, then marks the timetables
/// ready, publishing the nearby stops in the same step.
fn use_timetable_database(radio: &Radio<Data, DataChannel>, state: NearbyState) {
    let mut ready = radio.slice_mut(DataChannel::StopsUpdate, |s| {
        &mut s.transit_data.timetable_ready
    });
    let mut depot_destinations = radio.slice_mut(DataChannel::StopsUpdate, |s| {
        &mut s.transit_data.depot_destinations
    });
    let mut timetables_failed =
        radio.slice_mut(DataChannel::StateUpdate, |s| &mut s.timetables_failed);
    let mut timetable_rebuild =
        radio.slice_mut(DataChannel::StateUpdate, |s| &mut s.timetable_rebuild);
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    let filter = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.nearby);
    let favourites = radio.slice(DataChannel::FavouritesUpdate, |s| &s.favourites);
    let opened = radio.slice(DataChannel::SearchUpdate, |s| &s.opened_stops);
    let mut warnings = Warnings::new(radio);

    use_hook(|| {
        let mut state = state.clone();
        spawn(async move {
            log::debug!(
                "Startup: timetable refresh starts at {} ms",
                ms_since_start()
            );
            let db_path = db::path();

            // Saved timetables that can't be fully migrated are only
            // replaced once the user agrees. Where the developer marked the
            // missing data as optional, they can also keep them for now.
            let upgrade = blocking::unblock({
                let db_path = db_path.clone();
                move || db::upgrade(&db_path)
            })
            .await;
            let ask = match upgrade {
                Ok(Upgrade::Rebuild { version }) => Some((version, false)),
                Ok(Upgrade::Blank { version }) => Some((version, true)),
                Ok(Upgrade::Silent) => None,
                Err(e) => {
                    log::error!("Could not check the timetable database's version: {e}");
                    None
                }
            };
            if let Some((version, can_wait)) = ask {
                log::warn!(
                    "Timetable database is version {version}, which can't be fully migrated \
                     to {}; asking before downloading the timetables again",
                    db::SCHEMA_VERSION
                );
                let (answer, mut answers) = futures_channel::mpsc::unbounded();
                *timetable_rebuild.write() = Some(RebuildRequest { can_wait, answer });
                let choice = answers.next().await.unwrap_or(RebuildAnswer::DownloadNow);
                *timetable_rebuild.write() = None;
                match choice {
                    RebuildAnswer::DownloadNow => {
                        log::info!("The user chose to download the timetables again");
                        let rebuilt = blocking::unblock({
                            let db_path = db_path.clone();
                            move || db::rebuild(&db_path)
                        })
                        .await;
                        if let Err(e) = rebuilt {
                            log::error!("Could not empty the timetable database: {e}");
                        }
                    }
                    RebuildAnswer::Later => log::info!(
                        "The user kept the saved timetables; the missing data fills with \
                         the next download"
                    ),
                }
            }

            // Not waited for: nothing depends on it.
            blocking::unblock(|| {
                for name in OLD_CACHE_FILES {
                    let _ = std::fs::remove_file(app_cache_dir().join(name));
                }
            })
            .detach();

            // Read while the server is asked for newer copies; used only if
            // the database turns out to be up to date.
            let prepared_depots = blocking::unblock({
                let db_path = db_path.clone();
                move || -> Result<HashSet<String>, LoadError> {
                    Ok(db::depot_destinations(&db::open_reader(&db_path)?)?)
                }
            });

            // Without a connection and without a database neither can load,
            // so keep retrying instead of giving up.
            let mut unchanged = true;
            loop {
                let (stops, routes) = refresh_feeds(&db_path, false).await;
                // A feed that did refresh may have changed the data, even
                // if the other failed.
                unchanged &= ![&stops, &routes]
                    .iter()
                    .any(|feed| feed.as_ref().is_ok_and(|feed| feed.imported));
                match (stops, routes) {
                    (Ok(stops), Ok(routes)) => {
                        warnings.update(stops, routes);
                        state.checked_at.set(Utc::now().timestamp());
                        break;
                    }
                    (stops, routes) => {
                        let error = stops.err().or(routes.err()).unwrap();
                        log::error!("Error loading timetables: {error}");
                        timetables_failed.set_if_modified(true);
                        smol::Timer::after(TIMETABLE_RETRY_INTERVAL).await;
                    }
                }
            }
            timetables_failed.set_if_modified(false);
            log::debug!("Startup: both feeds refreshed at {} ms", ms_since_start());

            // What was read before the check still holds if no feed changed,
            // for the location and day it was read for.
            let current = *location.peek();
            let current_find = *state.find_closest.peek();
            let current_search = NearbySearch::new(*filter.peek(), current_find);
            let current_favourites = favourites.peek().clone();
            let current_opened = opened.peek().clone();
            let clock = ServiceClock::now();
            let key = LookupKey {
                location: current,
                search: current_search,
                day: clock.today,
                favourites: current_favourites.clone(),
                opened: current_opened.clone(),
            };
            let prepared_depots = prepared_depots.await.ok().filter(|_| unchanged);
            let pending = state
                .pending
                .borrow_mut()
                .take()
                .filter(|lookup| unchanged && lookup.key() == key);
            let nothing_to_look_up =
                current.is_none() && current_favourites.is_empty() && current_opened.is_empty();
            log::debug!(
                "Startup: prepared depots {}, prepared stops {}",
                if prepared_depots.is_some() {
                    "used"
                } else {
                    "not used"
                },
                if pending.is_some() {
                    "used"
                } else {
                    "not used"
                },
            );

            let read = match (prepared_depots, pending) {
                (Some(depots), pending) if pending.is_some() || nothing_to_look_up => {
                    Ok((depots, pending))
                }
                (prepared_depots, _) => {
                    let loaded = loaded_stops(&state.timetables.peek(), clock);
                    let db_path = db_path.clone();
                    blocking::unblock(move || -> Result<_, LoadError> {
                        let conn = db::open_reader(&db_path)?;
                        let depots = match prepared_depots {
                            Some(depots) => depots,
                            None => db::depot_destinations(&conn)?,
                        };
                        let lookup = if nothing_to_look_up {
                            None
                        } else {
                            Some(look_up(
                                &conn,
                                current,
                                current_search,
                                &current_favourites,
                                &current_opened,
                                clock,
                                &loaded,
                            )?)
                        };
                        Ok((depots, lookup))
                    })
                    .await
                }
            };

            match read {
                Ok((depots, lookup)) => {
                    *depot_destinations.write() = depots;
                    if let Some(lookup) = lookup {
                        // Counts as the latest lookup, so one still running
                        // from before the check is not published over it.
                        state.latest.fetch_add(1, Ordering::Relaxed);
                        state.apply(lookup);
                    }
                }
                Err(e) => log::error!("Error reading the timetable database: {e}"),
            }

            *ready.write() = true;
            log::info!("Startup: timetables ready after {} ms", ms_since_start());
        });
    });
}

/// Lists the served stops around the user's location and loads the
/// timetables of those not loaded yet, in one step off the UI thread, so a
/// stop appears with its timetable. Runs when the location or the service
/// day changes, and already before the timetables are ready: that result is
/// kept aside for [`use_timetable_database`] to publish.
fn use_stops_nearby(radio: &Radio<Data, DataChannel>, state: NearbyState) {
    let ready = radio.slice(DataChannel::StopsUpdate, |s| {
        &s.transit_data.timetable_ready
    });
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    let filter = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.nearby);
    let favourites = radio.slice(DataChannel::FavouritesUpdate, |s| &s.favourites);
    let opened = radio.slice(DataChannel::SearchUpdate, |s| &s.opened_stops);
    // Ticks once a second, so a new service day is noticed at midnight.
    let now = radio.slice(DataChannel::TickUpdate, |s| &s.now);

    use_side_effect(move || {
        let _ = now.read();
        let is_ready = *ready.read();
        let current = *location.read();
        let current_find = *state.find_closest.read();
        let current_search = NearbySearch::new(*filter.read(), current_find);
        let current_favourites = favourites.read().clone();
        let current_opened = opened.read().clone();
        if current.is_none() && current_favourites.is_empty() && current_opened.is_empty() {
            // The last favourite was removed, the last search result closed or
            // a fixed location switched off, with no location to look up.
            let mut state = state.clone();
            if state.last.borrow_mut().take().is_none() {
                return;
            }
            // One still running isn't wanted any more.
            state.latest.fetch_add(1, Ordering::Relaxed);
            state.pending.borrow_mut().take();
            state.favourite_stops.set_if_modified(Vec::new());
            state.opened_stops.set_if_modified(Vec::new());
            state.nearby_looked_up.set_if_modified(false);
            state.find_closest.set_if_modified(FindClosest::Idle);
            state.stops_radius.set_if_modified(Vec::new());
            return;
        }
        let clock = ServiceClock::now();
        let key = LookupKey {
            location: current,
            search: current_search,
            day: clock.today,
            favourites: current_favourites.clone(),
            opened: current_opened.clone(),
        };
        if state.last.borrow().as_ref() == Some(&key) {
            return;
        }
        *state.last.borrow_mut() = Some(key);

        // Peeked, not read: loading timetables must not trigger a lookup.
        let loaded = loaded_stops(&state.timetables.peek(), clock);
        let lookup_id = state.latest.fetch_add(1, Ordering::Relaxed) + 1;
        let mut state = state.clone();
        let ready = ready.clone();
        spawn(async move {
            let started = std::time::Instant::now();
            let result = blocking::unblock(move || -> Result<_, LoadError> {
                let conn = db::open_reader(&db::path())?;
                Ok(look_up(
                    &conn,
                    current,
                    current_search,
                    &current_favourites,
                    &current_opened,
                    clock,
                    &loaded,
                )?)
            })
            .await;
            if let Ok(lookup) = &result
                && !lookup.new_timetables.is_empty()
            {
                log::info!(
                    "Loaded the timetables of {} stops ({} departures) in {} ms",
                    lookup.new_timetables.len(),
                    lookup
                        .new_timetables
                        .iter()
                        .map(|(_, timetable)| timetable.len())
                        .sum::<usize>(),
                    started.elapsed().as_millis()
                );
            }
            if state.latest.load(Ordering::Relaxed) != lookup_id {
                return;
            }
            match result {
                Ok(lookup) if *ready.peek() => state.apply(lookup),
                Ok(lookup) => *state.pending.borrow_mut() = Some(lookup),
                // Before the first refresh there may be no database yet;
                // the refresh does its own lookup then.
                Err(_) if !is_ready => {}
                Err(e) => {
                    log::error!("Error finding nearby stops: {e}");
                    // Try again on the next tick.
                    *state.last.borrow_mut() = None;
                }
            }
        });
    });
}

/// Runs the search for the closest stops, a step further each time, so the user
/// sees it reach further. Here rather than on the page, so leaving the page
/// doesn't stop it.
fn use_find_closest(radio: &Radio<Data, DataChannel>, state: NearbyState) {
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    let filter = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.nearby);

    use_side_effect(move || {
        let find = *state.find_closest.read();
        let FindClosest::Searching { radius } = find else {
            return;
        };
        let mut find_closest = state.find_closest.clone();
        let location = location.clone();
        let filter = filter.clone();
        spawn(async move {
            smol::Timer::after(FIND_CLOSEST_STEP_INTERVAL).await;
            let filter = *filter.peek();
            let Some(from) = *location.peek() else {
                find_closest.set_if_modified(FindClosest::Idle);
                return;
            };
            let found = blocking::unblock(move || -> Result<_, LoadError> {
                let conn = db::open_reader(&db::path())?;
                let stops = db::stops_near(&conn, from.0, from.1, radius, filter.transport)?;
                Ok(!stops.is_empty())
            })
            .await;
            // Over meanwhile, or another task already took this step.
            if *find_closest.peek() != find {
                return;
            }
            let next = wider_radius(radius);
            find_closest.set(match found {
                Ok(true) => {
                    log::info!("Closest stops: found within {radius} m");
                    FindClosest::Found { radius }
                }
                Ok(false) if next <= FIND_CLOSEST_MAX_METERS => {
                    FindClosest::Searching { radius: next }
                }
                Ok(false) => {
                    log::info!("Closest stops: none within {radius} m");
                    FindClosest::NotFound { from, filter }
                }
                Err(e) => {
                    log::error!("Error finding the closest stops: {e}");
                    FindClosest::Idle
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{self, CENTER, WEDNESDAY};
    use crate::utils::settings::{NearbyDistance, ShownTransport};

    fn ids(stops: &[StopRadius]) -> Vec<&str> {
        stops.iter().map(|stop| stop.stop_id.as_str()).collect()
    }

    #[test]
    fn timetables_are_checked_again_after_a_while_or_back_online() {
        assert!(!recheck_due(1030, 1000, false, false), "just checked");
        assert!(recheck_due(1060, 1000, false, false));
        assert!(recheck_due(900, 1000, false, false), "clock set back");
        // Back online only matters if the last check failed.
        assert!(recheck_due(1005, 1000, true, true));
        assert!(!recheck_due(1005, 1000, true, false));
        assert!(!recheck_due(1005, 1000, false, true));
    }

    /// 120 m south of Viru 10001-1, and 164 m from its sister 10001-2.
    const SOUTH_OF_VIRU: (f64, f64) = (CENTER.0 - 120.0 / 111_000.0, CENTER.1);

    #[test]
    fn a_lone_stop_in_range_comes_with_its_sister() {
        let conn = test_fixtures::db();
        let clock = test_fixtures::clock(WEDNESDAY, 3, 8, 0);
        assert_eq!(
            ids(&db::stops_near(
                &conn,
                SOUTH_OF_VIRU.0,
                SOUTH_OF_VIRU.1,
                NearbyDistance::Near.meters(),
                ShownTransport::default()
            )
            .unwrap()),
            ["10001-1"]
        );

        let lookup = look_up(
            &conn,
            Some(SOUTH_OF_VIRU),
            NearbySearch::default(),
            &[],
            &[],
            clock,
            &HashSet::new(),
        )
        .unwrap();

        assert_eq!(ids(&lookup.nearby), ["10001-1", "10001-2"]);
        assert!(lookup.nearby[1].distance.unwrap() > NearbyDistance::Near.meters() as u64);
        let loaded: Vec<&str> = lookup
            .new_timetables
            .iter()
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(loaded, ["10001-1", "10001-2"]);
    }

    /// 400 m south of Viru 10001-1: nothing within 150 m.
    const FAR_SOUTH: (f64, f64) = (CENTER.0 - 400.0 / 111_000.0, CENTER.1);

    fn look_up_nearby(location: Location, wider: Option<f64>) -> Lookup {
        let search = NearbySearch {
            wider,
            ..NearbySearch::default()
        };
        look_up(
            &test_fixtures::db(),
            Some(location),
            search,
            &[],
            &[],
            test_fixtures::clock(WEDNESDAY, 3, 8, 0),
            &HashSet::new(),
        )
        .unwrap()
    }

    #[test]
    fn the_search_for_the_closest_stops_goes_up_in_steps() {
        assert_eq!(wider_radius(150.0), 200.0);
        assert_eq!(wider_radius(200.0), 300.0);
        assert_eq!(wider_radius(500.0), 600.0);
        assert_eq!(wider_radius(4_900.0), FIND_CLOSEST_MAX_METERS);
    }

    #[test]
    fn the_wider_radius_is_used_only_while_nothing_is_in_range() {
        assert!(look_up_nearby(FAR_SOUTH, None).nearby.is_empty());

        let wider = look_up_nearby(FAR_SOUTH, Some(500.0));
        assert!(wider.widened);
        assert!(ids(&wider.nearby).contains(&"10001-1"));
        assert!(!wider.new_timetables.is_empty());

        let near = look_up_nearby(CENTER, Some(500.0));
        assert!(!near.widened);
        assert_eq!(ids(&near.nearby), ids(&look_up_nearby(CENTER, None).nearby));
    }

    #[test]
    fn the_search_for_the_closest_stops_ends_when_it_no_longer_applies() {
        use FindClosest::*;
        let searching = Searching { radius: 300.0 };
        let found = Found { radius: 500.0 };
        let not_found = NotFound {
            from: FAR_SOUTH,
            filter: NearbyFilter::default(),
        };
        let none = look_up_nearby(FAR_SOUTH, None);
        let widened = look_up_nearby(FAR_SOUTH, Some(500.0));
        let near = look_up_nearby(CENTER, Some(500.0));

        for find in [searching, found, not_found] {
            assert_eq!(find_closest_after(find, &none), find);
            assert_eq!(find_closest_after(find, &near), Idle);
        }
        assert_eq!(find_closest_after(found, &widened), found);

        // Walked out of reach of the stops it found: searches on.
        let mut left = look_up_nearby(FAR_SOUTH, None);
        left.search.wider = Some(500.0);
        assert_eq!(
            find_closest_after(found, &left),
            Searching { radius: 600.0 }
        );
        left.search.wider = Some(FIND_CLOSEST_MAX_METERS);
        let furthest = Found {
            radius: FIND_CLOSEST_MAX_METERS,
        };
        assert_eq!(find_closest_after(furthest, &left), Idle);

        let moved = look_up_nearby((FAR_SOUTH.0 - 0.002, FAR_SOUTH.1), None);
        assert_eq!(find_closest_after(not_found, &moved), Idle);
        let mut filtered = look_up_nearby(FAR_SOUTH, None);
        filtered.search.filter.transport.trams = false;
        assert_eq!(find_closest_after(not_found, &filtered), Idle);
        let mut lost = look_up_nearby(FAR_SOUTH, None);
        lost.location = None;
        assert_eq!(find_closest_after(searching, &lost), Idle);
    }

    #[test]
    fn two_stops_in_range_bring_no_sisters() {
        // Both Viru platforms are in range at the centre; Kaubamaja's
        // 10002-1 has no sister, and nothing is added.
        let conn = test_fixtures::db();
        let clock = test_fixtures::clock(WEDNESDAY, 3, 8, 0);
        let near = db::stops_near(
            &conn,
            CENTER.0,
            CENTER.1,
            NearbyDistance::Near.meters(),
            ShownTransport::default(),
        )
        .unwrap();
        let lookup = look_up(
            &conn,
            Some(CENTER),
            NearbySearch::default(),
            &[],
            &[],
            clock,
            &HashSet::new(),
        )
        .unwrap();
        assert!(near.len() > 1);
        assert_eq!(ids(&lookup.nearby), ids(&near));
    }

    #[test]
    fn a_favourite_out_of_range_comes_with_its_timetable() {
        let conn = test_fixtures::db();
        let clock = test_fixtures::clock(WEDNESDAY, 3, 8, 0);
        let favourites = vec!["10011-1".to_string(), "10001-1".to_string()];
        let lookup = look_up(
            &conn,
            Some(CENTER),
            NearbySearch::default(),
            &favourites,
            &[],
            clock,
            &HashSet::new(),
        )
        .unwrap();

        assert!(!ids(&lookup.nearby).contains(&"10011-1"));
        assert_eq!(ids(&lookup.favourite_stops), ["10001-1", "10011-1"]);
        let loaded: Vec<&str> = lookup
            .new_timetables
            .iter()
            .map(|(id, _)| id.as_str())
            .collect();
        assert!(loaded.contains(&"10011-1"));
        // Viru is both nearby and a favourite: loaded once.
        assert_eq!(loaded.iter().filter(|id| **id == "10001-1").count(), 1);
    }

    #[test]
    fn favourites_are_looked_up_without_a_location() {
        let conn = test_fixtures::db();
        let clock = test_fixtures::clock(WEDNESDAY, 3, 8, 0);
        let lookup = look_up(
            &conn,
            None,
            NearbySearch::default(),
            &["10011-1".to_string()],
            &[],
            clock,
            &HashSet::new(),
        )
        .unwrap();
        assert!(lookup.nearby.is_empty());
        assert_eq!(ids(&lookup.favourite_stops), ["10011-1"]);
        assert_eq!(lookup.favourite_stops[0].distance, None);
        assert_eq!(lookup.new_timetables.len(), 1);
    }

    #[test]
    fn an_opened_search_result_comes_with_its_timetable() {
        let conn = test_fixtures::db();
        let clock = test_fixtures::clock(WEDNESDAY, 3, 8, 0);
        let lookup = look_up(
            &conn,
            None,
            NearbySearch::default(),
            &[],
            &["10013-1".to_string()],
            clock,
            &HashSet::new(),
        )
        .unwrap();
        assert!(lookup.favourite_stops.is_empty());
        assert_eq!(ids(&lookup.opened_stops), ["10013-1"]);
        assert_eq!(lookup.new_timetables.len(), 1);
        assert_eq!(lookup.new_timetables[0].0, "10013-1");
    }
}
