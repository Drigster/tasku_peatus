//! Loads the small, hand-made transit network in `testdata/` for unit tests.
//! `testdata/README.md` describes what each stop and route is there to cover.

use std::collections::HashMap;

use crate::{
    components::ServiceClock,
    utils::transit::{
        TransitData, attach_routes, collect_depot_destinations,
        parsers::{
            departures::{Departures, parse_departures},
            routes::{Routes, routes_from_feed},
            stops::{Stop, parse_stops},
        },
    },
};

pub const STOPS_TXT: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/stops.txt"));
pub const ROUTES_TXT: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/routes.txt"));
pub const ROUTES_REAL_EXCERPT_TXT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/testdata/routes_real_excerpt.txt"
));
pub const DEPARTURES_TXT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/testdata/departures.txt"
));

/// Siri ids the departures fixture was requested for. 1001 is Viru, 1003
/// Kaubamaja, which has no block in the response.
pub const DEPARTURES_REQUESTED: [&str; 2] = ["1001", "1003"];

/// Feed day numbers (days since 1970-01-01) used by the tests.
pub const WEDNESDAY: u32 = 20789; // 2026-12-02, an ordinary workday
pub const SATURDAY: u32 = 20792; // 2026-12-05
/// 2026-12-24, a Thursday in SpecialDates group 1 only.
pub const HOLIDAY_GROUP_1: u32 = 20811;
/// 2026-12-25, a Friday in SpecialDates groups 1 and 2.
pub const HOLIDAY_GROUPS_1_AND_2: u32 = 20812;

/// The centre of the fixture network, at stop 10001-1 (Viru).
pub const CENTER: (f64, f64) = (59.437, 24.7536);

pub fn clock(today: u32, weekday: u8, hours: u32, minutes: u32) -> ServiceClock {
    ServiceClock {
        now_minutes: hours * 60 + minutes,
        weekday,
        today,
    }
}

pub fn routes() -> Routes {
    routes_from_feed(ROUTES_TXT.to_string())
}

pub fn stops() -> HashMap<String, Stop> {
    parse_stops(STOPS_TXT.to_string())
}

/// Stops with their routes attached, as `use_stops` leaves them.
pub fn transit_data() -> TransitData {
    let mut stops = stops();
    attach_routes(&mut stops, routes());
    TransitData {
        depot_destinations: collect_depot_destinations(&stops),
        stops,
        ..Default::default()
    }
}

/// The live departures fixture, parsed.
pub fn live_departures() -> Departures {
    let chunk = DEPARTURES_REQUESTED.map(String::from).to_vec();
    parse_departures(&[(chunk, DEPARTURES_TXT.to_string())])
        .expect("fixture parses")
        .0
}
