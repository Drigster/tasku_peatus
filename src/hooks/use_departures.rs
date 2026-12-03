use std::{collections::HashMap, time::Duration};

use chrono::Utc;
use freya::{prelude::*, radio::Radio};

use crate::{
    launch_config::{Data, DataChannel},
    utils::transit::parsers::{departures::get_departures, stops::StopRadius},
};

/// The SIRI ids of the nearby and favourite stops, each once.
fn siri_ids(nearby: &[StopRadius], favourites: &[StopRadius]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for stop in nearby.iter().chain(favourites) {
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
    let mut departures = radio.slice_mut(DataChannel::DeparturesUpdate, |s| {
        &mut s.transit_data.departures
    });
    let mut fetched_at = radio.slice_mut(DataChannel::DeparturesUpdate, |s| {
        &mut s.departures_fetched_at
    });

    use_hook(|| {
        spawn(async move {
            let mut next_update = Utc::now();
            loop {
                if next_update > Utc::now() {
                    smol::Timer::after((next_update - Utc::now()).to_std().unwrap()).await;
                    continue;
                }

                let siri_ids = siri_ids(&stops_radius.read(), &favourite_stops.read());
                if siri_ids.is_empty() {
                    // Stops are still downloading/parsing. Back off rather than
                    // re-checking every 10ms, which pegged the UI executor at
                    // ~100 wake-ups per second for the whole startup window.
                    next_update += Duration::from_millis(500);
                    continue;
                }

                let stop_count = siri_ids.len();
                let started = std::time::Instant::now();
                let stops_departures = match get_departures(siri_ids).await {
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
                        stops_departures
                    }
                    Err(e) => {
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
            distance: None,
        }
    }

    #[test]
    fn live_departures_cover_nearby_and_favourite_stops_once() {
        let nearby = [stop("10001-1", "1001"), stop("10002-1", "1003")];
        let favourites = [stop("10011-1", "1011"), stop("10001-1", "1001")];
        assert_eq!(siri_ids(&nearby, &favourites), ["1001", "1003", "1011"]);
    }
}
