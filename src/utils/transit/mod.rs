use std::collections::{HashMap, HashSet};

use crate::utils::transit::parsers::{
    routes::{DEPOT_DESTINATION_KEY, Routes},
    stops::{Stop, StopRadius},
};

pub mod cache;
pub mod parsers;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TransitData {
    pub stops: HashMap<String, Stop>, // stop_id -> Stop
    pub stops_radius: Vec<StopRadius>,

    pub departures: parsers::departures::Departures,

    /// Destination names that belong to depot runs. The live feed reports a
    /// destination name but no destination key, so this is how a live-only
    /// departure is recognised as a depot run.
    pub depot_destinations: HashSet<String>,
}

/// Gives each stop the routes that serve it. Routes for stops missing from
/// `stops` are dropped.
pub fn attach_routes(stops: &mut HashMap<String, Stop>, routes: Routes) {
    for (stop_id, route) in routes {
        if let Some(stop) = stops.get_mut(&stop_id) {
            stop.routes = route;
        }
    }
}

/// Destination names of every depot run, see `TransitData::depot_destinations`.
/// Collected once rather than rescanned per render: the set is a property of
/// the network, not of any one stop.
pub fn collect_depot_destinations(stops: &HashMap<String, Stop>) -> HashSet<String> {
    stops
        .values()
        .flat_map(|stop| &stop.routes)
        .filter(|route| route.destination_key == DEPOT_DESTINATION_KEY)
        .map(|route| route.destination_name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{test_fixtures, utils::transit::parsers::routes::RouteType};

    #[test]
    fn routes_are_attached_to_their_stops() {
        let data = test_fixtures::transit_data();

        assert_eq!(data.stops["10001-1"].routes.len(), 6);
        assert_eq!(data.stops["10001-2"].routes.len(), 1);
        assert!(data.stops["10003-1"].routes.is_empty());
        assert!(
            data.stops["10002-1"]
                .routes
                .iter()
                .all(|route| route.route_type == RouteType::Bus("5".into()))
        );
    }

    #[test]
    fn routes_for_unknown_stops_are_dropped() {
        let mut stops = test_fixtures::stops();
        let mut routes = test_fixtures::routes();
        let ring = routes["10013-1"].clone();
        routes.insert("missing".into(), ring);

        attach_routes(&mut stops, routes);
        assert!(!stops.contains_key("missing"));
    }

    #[test]
    fn depot_destinations_come_from_depot_runs_only() {
        let data = test_fixtures::transit_data();
        assert_eq!(
            data.depot_destinations,
            HashSet::from(["Pärnu mnt depoo".to_string()])
        );
    }
}
