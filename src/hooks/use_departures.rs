use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

use chrono::Utc;
use freya::{prelude::*, radio::Radio};
use smol::{
    channel::{self, Receiver},
    future,
};

use crate::{
    launch_config::{Data, DataChannel},
    utils::transit::parsers::{departures::get_departures, stops::StopRadius},
};

/// How often to look for a stop that has no live departures yet, such as a
/// search result just opened, between the regular refreshes.
const NEW_STOP_CHECK: Duration = Duration::from_millis(500);

/// How old the live departures must be to be fetched again when the app comes
/// back to the front, so a quick look at the notifications doesn't.
const REFETCH_AFTER_SECONDS: i64 = 5;

/// Whether coming back to the app should fetch the departures again, given when
/// the last fetch started. One that failed is always tried again.
fn refetch_due(now: i64, started_at: i64, failed: bool) -> bool {
    // Outside the range also when the clock was set back.
    failed || !(0..REFETCH_AFTER_SECONDS).contains(&(now - started_at))
}

/// Gets a message each time the app comes back to the front.
fn use_app_return() -> Receiver<()> {
    let (sender, receiver) = use_hook(|| channel::bounded(1));
    let focused = use_hook(|| Platform::get().current_window().is_app_focused);
    let first_run = use_hook(|| Rc::new(Cell::new(true)));
    use_side_effect(move || {
        // Runs only when the focus changes. Leaving and returning can arrive
        // together once the app is resumed, so being in front is enough.
        let is_focused = *focused.read();
        if !first_run.replace(false) && is_focused {
            // Full when a return is already waiting to be handled.
            let _ = sender.try_send(());
        }
    });
    receiver
}

/// Waits for the app to come back to the front.
async fn app_return(returns: &Receiver<()>) {
    if returns.recv().await.is_err() {
        future::pending::<()>().await;
    }
}

/// The SIRI ids of the nearby and favourite stops and the opened search
/// results, each once.
fn siri_ids(
    nearby: &[StopRadius],
    favourites: &[StopRadius],
    opened: &[StopRadius],
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for stop in nearby.iter().chain(favourites).chain(opened) {
        if !ids.contains(&stop.siri_id) {
            ids.push(stop.siri_id.clone());
        }
    }
    ids
}

pub fn use_departures(radio: &Radio<Data, DataChannel>) {
    let stops_radius = radio.slice(DataChannel::StopsRadiusUpdate, |s| {
        &s.transit_data.stops_radius
    });
    let favourite_stops = radio.slice(DataChannel::FavouritesUpdate, |s| {
        &s.transit_data.favourite_stops
    });
    let opened_stops = radio.slice(DataChannel::SearchUpdate, |s| &s.transit_data.opened_stops);
    let mut departures = radio.slice_mut(DataChannel::DeparturesUpdate, |s| {
        &mut s.transit_data.departures
    });
    let mut fetched_at = radio.slice_mut(DataChannel::DeparturesUpdate, |s| {
        &mut s.departures_fetched_at
    });
    let mut offline = radio.slice_mut(DataChannel::OfflineUpdate, |s| &mut s.offline);
    let returns = use_app_return();

    use_hook(|| {
        spawn(async move {
            let mut next_update = Utc::now();
            // The stops the last fetch asked for.
            let mut fetched: Vec<String> = Vec::new();
            // When the last fetch started, and whether it failed.
            let mut started_at = 0;
            let mut failed = false;
            loop {
                let siri_ids = siri_ids(
                    &stops_radius.read(),
                    &favourite_stops.read(),
                    &opened_stops.read(),
                );
                let has_new_stop = siri_ids.iter().any(|id| !fetched.contains(id));
                if next_update > Utc::now() && !has_new_stop {
                    let wait = (next_update - Utc::now()).to_std().unwrap_or_default();
                    let timer = async {
                        smol::Timer::after(wait.min(NEW_STOP_CHECK)).await;
                        false
                    };
                    let came_back = async {
                        app_return(&returns).await;
                        true
                    };
                    if future::or(timer, came_back).await
                        && refetch_due(Utc::now().timestamp(), started_at, failed)
                    {
                        log::info!("Back in the app, refreshing the live departures");
                        next_update = Utc::now();
                    }
                    continue;
                }

                if siri_ids.is_empty() {
                    // Stops are still downloading/parsing. Back off rather than
                    // re-checking every 10ms, which pegged the UI executor at
                    // ~100 wake-ups per second for the whole startup window.
                    next_update += Duration::from_millis(500);
                    continue;
                }

                fetched = siri_ids.clone();
                let stop_count = siri_ids.len();
                let started = std::time::Instant::now();
                started_at = Utc::now().timestamp();
                let fetch = async { Some(get_departures(siri_ids).await) };
                // A request cut off in the background may never be answered.
                let interrupted = async {
                    loop {
                        app_return(&returns).await;
                        if refetch_due(Utc::now().timestamp(), started_at, false) {
                            return None;
                        }
                    }
                };
                let Some(result) = future::or(fetch, interrupted).await else {
                    log::info!("Back in the app, restarting the live departures request");
                    next_update = Utc::now();
                    continue;
                };
                failed = result.is_err();
                let stops_departures = match result {
                    Ok(stops_departures) => {
                        let departure_count: usize = stops_departures
                            .0
                            .values()
                            .flat_map(|routes| routes.values())
                            .map(Vec::len)
                            .sum();
                        log::info!(
                            "Live departures: {departure_count} at {stop_count} stops in {} ms, next refresh in {} s",
                            started.elapsed().as_millis(),
                            stops_departures.1
                        );
                        offline.set_if_modified(false);
                        stops_departures
                    }
                    Err(e) => {
                        offline.set_if_modified(true);
                        log::error!(
                            "Error getting departures for {stop_count} stops after {} ms: {e}",
                            started.elapsed().as_millis()
                        );
                        (HashMap::new(), 30)
                    }
                };

                next_update = Utc::now() + Duration::from_secs(stops_departures.1.into());
                // Written before the departures themselves; no await separates
                // them, so no render can observe one without the other.
                *fetched_at.write() = Utc::now().timestamp();
                *departures.write() = stops_departures.0;

                // println!("Departures: {:?}", stops_departures.0);

                // let _ = fs::write(
                //     "departures.json",
                //     serde_json::to_string(&stops_departures.0).unwrap(),
                // );
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(id: &str, siri_id: &str) -> StopRadius {
        StopRadius {
            stop_id: id.to_string(),
            siri_id: siri_id.to_string(),
            name: String::new(),
            sister_id: None,
            distance: None,
        }
    }

    #[test]
    fn coming_back_refetches_departures_that_are_not_fresh() {
        assert!(!refetch_due(1004, 1000, false), "just fetched");
        assert!(refetch_due(1005, 1000, false));
        assert!(refetch_due(1001, 1000, true), "the last one failed");
        assert!(refetch_due(900, 1000, false), "clock set back");
    }

    #[test]
    fn live_departures_cover_every_shown_stop_once() {
        let nearby = [stop("10001-1", "1001"), stop("10002-1", "1003")];
        let favourites = [stop("10011-1", "1011"), stop("10001-1", "1001")];
        let opened = [stop("10013-1", "1013"), stop("10011-1", "1011")];
        assert_eq!(
            siri_ids(&nearby, &favourites, &[]),
            ["1001", "1003", "1011"]
        );
        assert_eq!(
            siri_ids(&nearby, &favourites, &opened),
            ["1001", "1003", "1011", "1013"]
        );
    }
}
