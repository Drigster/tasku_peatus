use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use freya::{prelude::*, radio::Radio};

use crate::{
    components::ServiceClock,
    launch_config::{Data, DataChannel, ms_since_start},
    utils::{
        preferences::app_cache_dir,
        transit::{
            cache::{self, LoadError},
            db::{self, TimetableEntry},
            parsers::{routes::refresh_routes, stops::refresh_stops},
        },
    },
};

/// How long to wait before trying again when the timetables could not be
/// loaded from either the server or the database.
const TIMETABLE_RETRY_INTERVAL: Duration = Duration::from_secs(10);

/// How far around the user stops are listed.
const STOPS_RADIUS_METERS: f64 = 150.0;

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

pub fn use_stops(radio: &Radio<Data, DataChannel>) {
    use_timetable_database(radio);
    use_stops_nearby(radio);
    use_stop_timetables(radio);
}

/// Brings both feeds in the database up to date, then marks the timetables
/// ready.
fn use_timetable_database(radio: &Radio<Data, DataChannel>) {
    let mut ready = radio.slice_mut(DataChannel::StopsUpdate, |s| {
        &mut s.transit_data.timetable_ready
    });
    let mut depot_destinations = radio.slice_mut(DataChannel::StopsUpdate, |s| {
        &mut s.transit_data.depot_destinations
    });
    let mut timetable_error = radio.slice_mut(DataChannel::StateUpdate, |s| &mut s.timetable_error);

    use_hook(|| {
        spawn(async move {
            let db_path = db::path();
            blocking::unblock(|| {
                for name in OLD_CACHE_FILES {
                    let _ = std::fs::remove_file(app_cache_dir().join(name));
                }
            })
            .await;

            // Independent downloads, so run them concurrently rather than
            // serializing two network round trips at startup. Without a
            // connection and without a database neither can load, so keep
            // retrying instead of giving up.
            loop {
                match smol::future::zip(
                    refresh_stops(db_path.clone()),
                    refresh_routes(db_path.clone()),
                )
                .await
                {
                    (Ok(()), Ok(())) => break,
                    (stops, routes) => {
                        let error = stops.err().or(routes.err()).unwrap();
                        log::error!("Error loading timetables: {error}");
                        timetable_error.set_if_modified(Some(
                            "Can't load timetables. Check your internet connection.".to_string(),
                        ));
                        smol::Timer::after(TIMETABLE_RETRY_INTERVAL).await;
                    }
                }
            }
            timetable_error.set_if_modified(None);

            let depots = blocking::unblock(move || -> Result<HashSet<String>, LoadError> {
                Ok(db::depot_destinations(&cache::open_db(&db_path)?)?)
            })
            .await;
            match depots {
                Ok(depots) => *depot_destinations.write() = depots,
                Err(e) => log::error!("Error reading depot destinations: {e}"),
            }

            *ready.write() = true;
            log::info!("Startup: timetables ready after {} ms", ms_since_start());
        });
    });
}

/// Lists the served stops around the user's location.
fn use_stops_nearby(radio: &Radio<Data, DataChannel>) {
    let ready = radio.slice(DataChannel::StopsUpdate, |s| &s.transit_data.timetable_ready);
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    let stops_radius = radio.slice_mut(DataChannel::StopsRadiusUpdate, |s| {
        &mut s.transit_data.stops_radius
    });
    // Lookups run off the UI thread and can finish out of order; only the
    // latest one is published.
    let latest = use_hook(|| Arc::new(AtomicU64::new(0)));

    use_side_effect(move || {
        if !*ready.read() {
            return;
        }
        let Some((lat, lon)) = *location.read() else {
            return;
        };

        let lookup = latest.fetch_add(1, Ordering::Relaxed) + 1;
        let latest = latest.clone();
        let mut stops_radius = stops_radius.clone();
        spawn(async move {
            let found = blocking::unblock(move || -> Result<_, LoadError> {
                let conn = cache::open_db(&db::path())?;
                Ok(db::stops_near(&conn, lat, lon, STOPS_RADIUS_METERS)?)
            })
            .await;
            if latest.load(Ordering::Relaxed) != lookup {
                return;
            }
            match found {
                Ok(found) => stops_radius.set_if_modified(found),
                Err(e) => log::error!("Error finding nearby stops: {e}"),
            }
        });
    });
}

/// Loads the timetables of the nearby stops for the current service day:
/// stops that come into range, and all of them again when the day changes.
fn use_stop_timetables(radio: &Radio<Data, DataChannel>) {
    let stops_radius = radio.slice(DataChannel::StopsRadiusUpdate, |s| {
        &s.transit_data.stops_radius
    });
    // Ticks once a second, so a new service day is noticed at midnight.
    let now = radio.slice(DataChannel::TickUpdate, |s| &s.now);
    let timetables = radio.slice_mut(DataChannel::TimetablesUpdate, |s| {
        &mut s.transit_data.timetables
    });
    let loading = use_hook(|| Rc::new(Cell::new(false)));

    use_side_effect(move || {
        let _ = now.read();
        if loading.get() {
            return;
        }

        let clock = ServiceClock::now();
        let nearby: Vec<String> = stops_radius
            .read()
            .iter()
            .map(|stop| stop.stop_id.clone())
            .collect();
        let missing: Vec<String> = {
            let timetables = timetables.read();
            nearby
                .iter()
                .filter(|stop_id| {
                    timetables.day != clock.today || !timetables.stops.contains_key(*stop_id)
                })
                .cloned()
                .collect()
        };
        if missing.is_empty() {
            return;
        }

        loading.set(true);
        let loading = loading.clone();
        let mut timetables = timetables.clone();
        spawn(async move {
            let loaded = blocking::unblock(
                move || -> Result<Vec<(String, Vec<TimetableEntry>)>, LoadError> {
                    let conn = cache::open_db(&db::path())?;
                    missing
                        .into_iter()
                        .map(|stop_id| {
                            let timetable =
                                db::stop_timetable(&conn, &stop_id, clock.today, clock.weekday)?;
                            Ok((stop_id, timetable))
                        })
                        .collect()
                },
            )
            .await;
            loading.set(false);

            match loaded {
                Ok(loaded) => {
                    let mut timetables = timetables.write();
                    if timetables.day != clock.today {
                        timetables.day = clock.today;
                        timetables.stops.clear();
                    }
                    if timetables.stops.len() + loaded.len() > MAX_CACHED_TIMETABLES {
                        timetables
                            .stops
                            .retain(|stop_id, _| nearby.contains(stop_id));
                    }
                    timetables.stops.extend(loaded);
                }
                Err(e) => log::error!("Error loading stop timetables: {e}"),
            }
        });
    });
}
