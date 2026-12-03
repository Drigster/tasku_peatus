use std::time::Duration;

use freya::{prelude::*, radio::Radio};

use crate::{
    launch_config::{Data, DataChannel, ms_since_start},
    utils::transit::{
        attach_routes, collect_depot_destinations,
        parsers::{
            routes::get_routes,
            stops::{get_stops, get_stops_in_radius},
        },
    },
};

/// How long to wait before trying again when the timetables could not be
/// loaded from either the server or the cache.
const TIMETABLE_RETRY_INTERVAL: Duration = Duration::from_secs(10);

pub fn use_stops(radio: &Radio<Data, DataChannel>) {
    let stops = radio.slice_mut(DataChannel::StopsUpdate, |s| &mut s.transit_data.stops);
    let mut depot_destinations = radio.slice_mut(DataChannel::StopsUpdate, |s| {
        &mut s.transit_data.depot_destinations
    });
    let mut timetable_error = radio.slice_mut(DataChannel::StateUpdate, |s| &mut s.timetable_error);
    use_hook(|| {
        let mut stops = stops.clone();
        spawn(async move {
            if !stops.read().is_empty() {
                return;
            }

            // Independent downloads, so run them concurrently rather than
            // serializing two network round trips at startup. Without a
            // connection and without a cache neither can load, so keep
            // retrying instead of giving up.
            let (mut new_stops, routes) = loop {
                match smol::future::zip(get_stops(), get_routes()).await {
                    (Ok(stops), Ok(routes)) => break (stops, routes),
                    (stops, routes) => {
                        let error = stops.err().or(routes.err()).unwrap();
                        log::error!("Error loading timetables: {error}");
                        timetable_error.set_if_modified(Some(
                            "Can't load timetables. Check your internet connection.".to_string(),
                        ));
                        smol::Timer::after(TIMETABLE_RETRY_INTERVAL).await;
                    }
                }
            };
            timetable_error.set_if_modified(None);

            attach_routes(&mut new_stops, routes);
            *depot_destinations.write() = collect_depot_destinations(&new_stops);

            *stops.write() = new_stops;
            log::info!("Startup: timetables ready after {} ms", ms_since_start());
        });
    });

    let mut stops_radius = radio.slice_mut(DataChannel::StopsRadiusUpdate, |s| {
        &mut s.transit_data.stops_radius
    });
    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    use_side_effect(move || {
        if stops.read().is_empty() || location.read().is_none() {
            return;
        }
        let current_location = location.read().unwrap();

        // Borrow the stop database rather than cloning it: it holds ~3.7k stops
        // with every route and timetable entry attached, and this effect runs on
        // every published location update.
        let new_stops_radius =
            get_stops_in_radius(&stops.read(), current_location.0, current_location.1, 150.0);

        stops_radius.set_if_modified(new_stops_radius);
    });
}
