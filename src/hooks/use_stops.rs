use std::{
    cell::RefCell,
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
use smol::stream::StreamExt;

use crate::{
    components::ServiceClock,
    launch_config::{Data, DataChannel, RebuildAnswer, RebuildRequest, ms_since_start},
    utils::{
        preferences::app_cache_dir,
        transit::{
            StopTimetables,
            cache::{LoadError, Refreshed},
            db::{self, TimetableEntry, Upgrade},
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

/// What a lookup is for: the user's location, if known, the service day and
/// the favourites and the opened search results. A lookup is repeated only
/// when one of them changes.
#[derive(Clone, PartialEq, Debug)]
struct LookupKey {
    location: Option<Location>,
    day: u32,
    favourites: Vec<String>,
    opened: Vec<String>,
}

/// The nearby stops at one location and the favourite stops, with the
/// timetables of those that were not loaded yet.
struct Lookup {
    location: Option<Location>,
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
            day: self.clock.today,
            favourites: self.favourites.clone(),
            opened: self.opened.clone(),
        }
    }
}

/// Finds the stops near `location`, if known, and the `favourites` and
/// `opened` search results wherever they are, and loads the timetables of
/// those not in `loaded`, for the service day in `clock`. Blocking.
fn look_up(
    conn: &Connection,
    location: Option<Location>,
    favourites: &[String],
    opened: &[String],
    clock: ServiceClock,
    loaded: &HashSet<String>,
) -> rusqlite::Result<Lookup> {
    let mut nearby = match location {
        Some((lat, lon)) => db::stops_near(conn, lat, lon, STOPS_RADIUS_METERS)?,
        None => Vec::new(),
    };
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
        favourites: favourites.to_vec(),
        opened: opened.to_vec(),
        clock,
        nearby,
        favourite_stops,
        opened_stops,
        new_timetables,
    })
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
    /// What the last lookup started was for, so the per-second tick doesn't
    /// repeat it.
    last: Rc<RefCell<Option<LookupKey>>>,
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
        *self.last.borrow_mut() = Some(lookup.key());
        let Lookup {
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
        last: use_hook(|| Rc::new(RefCell::new(None))),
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
    let mut timetable_rebuild =
        radio.slice_mut(DataChannel::StateUpdate, |s| &mut s.timetable_rebuild);
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    let favourites = radio.slice(DataChannel::FavouritesUpdate, |s| &s.favourites);
    let opened = radio.slice(DataChannel::SearchUpdate, |s| &s.opened_stops);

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
            let current_favourites = favourites.peek().clone();
            let current_opened = opened.peek().clone();
            let clock = ServiceClock::now();
            let key = LookupKey {
                location: current,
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
    let favourites = radio.slice(DataChannel::FavouritesUpdate, |s| &s.favourites);
    let opened = radio.slice(DataChannel::SearchUpdate, |s| &s.opened_stops);
    // Ticks once a second, so a new service day is noticed at midnight.
    let now = radio.slice(DataChannel::TickUpdate, |s| &s.now);

    use_side_effect(move || {
        let _ = now.read();
        let is_ready = *ready.read();
        let current = *location.read();
        let current_favourites = favourites.read().clone();
        let current_opened = opened.read().clone();
        if current.is_none() && current_favourites.is_empty() && current_opened.is_empty() {
            // The last favourite was removed or search result closed with no
            // location to look up.
            let mut state = state.clone();
            if !state.favourite_stops.peek().is_empty() {
                state.favourite_stops.set(Vec::new());
            }
            if !state.opened_stops.peek().is_empty() {
                state.opened_stops.set(Vec::new());
            }
            return;
        }
        let clock = ServiceClock::now();
        let key = LookupKey {
            location: current,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{self, CENTER, WEDNESDAY};

    fn ids(stops: &[StopRadius]) -> Vec<&str> {
        stops.iter().map(|stop| stop.stop_id.as_str()).collect()
    }

    /// 120 m south of Viru 10001-1, and 164 m from its sister 10001-2.
    const SOUTH_OF_VIRU: (f64, f64) = (CENTER.0 - 120.0 / 111_000.0, CENTER.1);

    #[test]
    fn a_lone_stop_in_range_comes_with_its_sister() {
        let conn = test_fixtures::db();
        let clock = test_fixtures::clock(WEDNESDAY, 3, 8, 0);
        assert_eq!(
            ids(
                &db::stops_near(&conn, SOUTH_OF_VIRU.0, SOUTH_OF_VIRU.1, STOPS_RADIUS_METERS)
                    .unwrap()
            ),
            ["10001-1"]
        );

        let lookup = look_up(&conn, Some(SOUTH_OF_VIRU), &[], &[], clock, &HashSet::new()).unwrap();

        assert_eq!(ids(&lookup.nearby), ["10001-1", "10001-2"]);
        assert!(lookup.nearby[1].distance.unwrap() > STOPS_RADIUS_METERS as u64);
        let loaded: Vec<&str> = lookup
            .new_timetables
            .iter()
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(loaded, ["10001-1", "10001-2"]);
    }

    #[test]
    fn two_stops_in_range_bring_no_sisters() {
        // Both Viru platforms are in range at the centre; Kaubamaja's
        // 10002-1 has no sister, and nothing is added.
        let conn = test_fixtures::db();
        let clock = test_fixtures::clock(WEDNESDAY, 3, 8, 0);
        let near = db::stops_near(&conn, CENTER.0, CENTER.1, STOPS_RADIUS_METERS).unwrap();
        let lookup = look_up(&conn, Some(CENTER), &[], &[], clock, &HashSet::new()).unwrap();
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
