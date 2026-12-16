use std::collections::{HashMap, HashSet};

use crate::utils::{
    settings::NearbyFilter,
    transit::{db::TimetableEntry, parsers::stops::StopRadius},
};

pub mod cache;
pub mod db;
pub mod parsers;
pub mod sisters;

/// The search for the closest stops, which the user can start when none are
/// nearby. Radii are in metres.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum FindClosest {
    #[default]
    Idle,
    Searching {
        radius: f64,
    },
    /// Stops this far are listed until one is nearby again.
    Found {
        radius: f64,
    },
    NotFound {
        from: (f64, f64),
        filter: NearbyFilter,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TransitData {
    /// Set once both feeds are in the timetable database, fresh or the newest
    /// copy available.
    pub timetable_ready: bool,

    pub stops_radius: Vec<StopRadius>,

    /// Whether the nearby stops were looked up for a location, so an empty
    /// list means there are none.
    pub nearby_looked_up: bool,

    pub find_closest: FindClosest,

    /// The user's favourite stops that the stops feed has, nearest first.
    pub favourite_stops: Vec<StopRadius>,

    /// The expanded search results, wherever they are.
    pub opened_stops: Vec<StopRadius>,

    /// Every served stop, for search; loaded when the Search tab first opens.
    pub search_index: Option<std::sync::Arc<crate::utils::search::SearchIndex>>,

    /// Timetables of the nearby stops, loaded from the database as stops come
    /// into range.
    pub timetables: StopTimetables,

    pub departures: parsers::departures::Departures,

    /// Destination names that belong to depot runs. The live feed reports a
    /// destination name but no destination key, so this is how a live-only
    /// departure is recognised as a depot run.
    pub depot_destinations: HashSet<String>,
}

/// Stop timetables for one service day.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StopTimetables {
    /// The feed day number the timetables are for.
    pub day: u32,
    /// Stop id → that day's timetable, ordered by minute.
    pub stops: HashMap<String, Vec<TimetableEntry>>,
}
