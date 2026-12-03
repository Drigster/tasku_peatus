use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use freya::{
    prelude::*,
    radio::{Radio, RadioSliceMut},
};
use rusqlite::Connection;

use crate::{
    components::ServiceClock,
    launch_config::{Data, DataChannel, ms_since_start},
    utils::{
        preferences::app_cache_dir,
        transit::{
            StopTimetables,
            cache::{LoadError, Refreshed},
            db::{self, TimetableEntry},
            parsers::{routes::refresh_routes, stops::StopRadius, stops::refresh_stops},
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

type Location = (f64, f64);

/// The nearby stops at one location, with the timetables of those that were
/// not loaded yet.
struct Lookup {
    location: Location,
    clock: ServiceClock,
    nearby: Vec<StopRadius>,
    new_timetables: Vec<(String, Vec<TimetableEntry>)>,
}

/// Finds the stops near `location` and loads the timetables of those not in
/// `loaded`, for the service day in `clock`. Blocking.
fn look_up(
    conn: &Connection,
    location: Location,
    clock: ServiceClock,
    loaded: &HashSet<String>,
) -> rusqlite::Result<Lookup> {
    let nearby = db::stops_near(conn, location.0, location.1, STOPS_RADIUS_METERS)?;
    let mut new_timetables = Vec::new();
    for stop in &nearby {
        if !loaded.contains(&stop.stop_id) {
            let timetable = db::stop_timetable(conn, &stop.stop_id, clock.today, clock.weekday)?;
            new_timetables.push((stop.stop_id.clone(), timetable));
        }
    }
    Ok(Lookup {
        location,
        clock,
        nearby,
        new_timetables,
    })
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
    timetables: RadioSliceMut<Data, StopTimetables, DataChannel>,
    /// The location and service day of the last lookup started, so the
    /// per-second tick doesn't repeat it.
    last: Rc<Cell<Option<(Location, u32)>>>,
    /// Lookups can finish out of order; only the latest one is published.
    latest: Arc<AtomicU64>,
    /// A lookup that finished before the timetables were ready. It read the
    /// database before the freshness check, so it is published only if that
    /// check changed nothing.
    pending: Rc<RefCell<Option<Lookup>>>,
}

impl NearbyState {
    /// Publishes a lookup: the timetables first, so the stops show with them.
    fn apply(&mut self, lookup: Lookup) {
        let Lookup {
            location,
            clock,
            nearby,
            new_timetables,
        } = lookup;
        self.last.set(Some((location, clock.today)));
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
                timetables
                    .stops
                    .retain(|stop_id, _| nearby.iter().any(|stop| &stop.stop_id == stop_id));
            }
            timetables.stops.extend(new_timetables);
        }
        // Logged when the set of stops changes, not on every distance change.
        let ids = |stops: &[StopRadius]| -> Vec<String> {
            let mut ids: Vec<String> = stops.iter().map(|stop| stop.stop_id.clone()).collect();
            ids.sort();
            ids
        };
        if ids(&self.stops_radius.peek()) != ids(&nearby) {
            let names: Vec<String> = nearby
                .iter()
                .map(|stop| format!("{} ({}, {} m)", stop.name, stop.stop_id, stop.distance))
                .collect();
            log::info!(
                "Nearby stops: {}",
                if names.is_empty() {
                    "none".to_string()
                } else {
                    names.join(", ")
                }
            );
        }
        self.stops_radius.set_if_modified(nearby);
    }
}

pub fn use_stops(radio: &Radio<Data, DataChannel>) {
    let state = NearbyState {
        stops_radius: radio.slice_mut(DataChannel::StopsRadiusUpdate, |s| {
            &mut s.transit_data.stops_radius
        }),
        timetables: radio.slice_mut(DataChannel::TimetablesUpdate, |s| {
            &mut s.transit_data.timetables
        }),
        last: use_hook(|| Rc::new(Cell::new(None))),
        latest: use_hook(|| Arc::new(AtomicU64::new(0))),
        pending: use_hook(|| Rc::new(RefCell::new(None))),
    };
    use_timetable_database(radio, state.clone());
    use_stops_nearby(radio, state);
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
    let mut timetable_error = radio.slice_mut(DataChannel::StateUpdate, |s| &mut s.timetable_error);
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);

    use_hook(|| {
        let mut state = state.clone();
        spawn(async move {
            log::debug!("Startup: timetable refresh starts at {} ms", ms_since_start());
            let db_path = db::path();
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

            // Independent downloads, so run them concurrently rather than
            // serializing two network round trips at startup. Without a
            // connection and without a database neither can load, so keep
            // retrying instead of giving up.
            let mut unchanged = true;
            loop {
                let (stops, routes) = smol::future::zip(
                    refresh_stops(db_path.clone()),
                    refresh_routes(db_path.clone()),
                )
                .await;
                // A feed that did refresh may have changed the data, even
                // if the other failed.
                unchanged &= !matches!(stops, Ok(Refreshed::Imported))
                    && !matches!(routes, Ok(Refreshed::Imported));
                match (stops, routes) {
                    (Ok(_), Ok(_)) => break,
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
            log::debug!("Startup: both feeds refreshed at {} ms", ms_since_start());

            // What was read before the check still holds if no feed changed,
            // for the location and day it was read for.
            let current = *location.peek();
            let clock = ServiceClock::now();
            let prepared_depots = prepared_depots.await.ok().filter(|_| unchanged);
            let pending = state.pending.borrow_mut().take().filter(|lookup| {
                unchanged && Some(lookup.location) == current && lookup.clock.today == clock.today
            });
            log::debug!(
                "Startup: prepared depots {}, prepared stops {}",
                if prepared_depots.is_some() { "used" } else { "not used" },
                if pending.is_some() { "used" } else { "not used" },
            );

            let read = match (prepared_depots, pending) {
                (Some(depots), pending) if pending.is_some() || current.is_none() => {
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
                        let lookup = current
                            .map(|location| look_up(&conn, location, clock, &loaded))
                            .transpose()?;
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
    let ready = radio.slice(DataChannel::StopsUpdate, |s| &s.transit_data.timetable_ready);
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    // Ticks once a second, so a new service day is noticed at midnight.
    let now = radio.slice(DataChannel::TickUpdate, |s| &s.now);

    use_side_effect(move || {
        let _ = now.read();
        let is_ready = *ready.read();
        let Some(current) = *location.read() else {
            return;
        };
        let clock = ServiceClock::now();
        if state.last.get() == Some((current, clock.today)) {
            return;
        }
        state.last.set(Some((current, clock.today)));

        // Peeked, not read: loading timetables must not trigger a lookup.
        let loaded = loaded_stops(&state.timetables.peek(), clock);
        let lookup_id = state.latest.fetch_add(1, Ordering::Relaxed) + 1;
        let mut state = state.clone();
        let ready = ready.clone();
        spawn(async move {
            let started = std::time::Instant::now();
            let result = blocking::unblock(move || -> Result<_, LoadError> {
                let conn = db::open_reader(&db::path())?;
                Ok(look_up(&conn, current, clock, &loaded)?)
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
                    state.last.set(None);
                }
            }
        });
    });
}
