use freya::{
    prelude::*,
    radio::{RadioChannel, RadioStation},
};
use geo::{Distance, Haversine, Point};
use smol::stream::StreamExt;

use crate::{app::app, utils::transit::TransitData};

pub static APP_DIR_NAME: &str = "tasku_peatus";

/// When the app started, for the startup timings in the log.
pub static APP_START: std::sync::LazyLock<std::time::Instant> =
    std::sync::LazyLock::new(std::time::Instant::now);

/// Milliseconds since [`APP_START`].
pub fn ms_since_start() -> u128 {
    APP_START.elapsed().as_millis()
}

/// Minimum movement before a new fix is published. Every published location
/// update recomputes the in-radius stop list, and Android delivers fixes as
/// often as once per second, so near-identical fixes are dropped.
const LOCATION_UPDATE_MIN_METERS: f64 = 10.0;

/// Whether a new `(lat, lon)` fix is far enough from the last published one to
/// publish. The first fix always is.
fn has_moved(previous: Option<(f64, f64)>, location: (f64, f64)) -> bool {
    match previous {
        None => true,
        Some(previous) => {
            Haversine.distance(
                Point::new(previous.1, previous.0),
                Point::new(location.1, location.0),
            ) >= LOCATION_UPDATE_MIN_METERS
        }
    }
}

/// Whether to point out what's new: after an update, until the user does
/// something about it. A first start only notes the version. Blocking.
fn note_version(settings: &mut crate::utils::settings::Settings) -> bool {
    use crate::utils::changelog::{OnStart, VERSION, on_start};
    let ran_before = crate::utils::settings::ran_before();
    match on_start(settings.seen_version.as_deref(), VERSION, ran_before) {
        OnStart::Nothing => false,
        OnStart::Tell => {
            log::info!(
                "Updated from {} to {VERSION}",
                settings
                    .seen_version
                    .as_deref()
                    .unwrap_or("an earlier version")
            );
            true
        }
        OnStart::Note => {
            settings.seen_version = Some(VERSION.to_string());
            if let Err(e) = crate::utils::settings::save(settings) {
                log::warn!("Could not save the settings: {e}");
            }
            false
        }
    }
}

#[allow(dead_code)]
pub fn build_launch_config() -> freya::prelude::LaunchConfig {
    std::sync::LazyLock::force(&APP_START);
    let mut radio_station = RadioStation::create_global(Data::default());

    let (state_tx, mut state_rx) = futures_channel::mpsc::unbounded::<ChannelSend>();

    radio_station.write_channel(DataChannel::NoUpdate).state_tx = Some(state_tx.clone());

    let favourites = crate::utils::favourites::load();
    log::info!("Favourites: {}", favourites.len());
    radio_station
        .write_channel(DataChannel::NoUpdate)
        .favourites = favourites;
    let mut settings = crate::utils::settings::load();
    crate::utils::log_file::set_detailed(settings.detailed_log());
    let whats_new = note_version(&mut settings);
    let mut data = radio_station.write_channel(DataChannel::NoUpdate);
    data.settings = settings;
    data.whats_new = whats_new;
    drop(data);

    LaunchConfig::new()
        .with_task(move |_| async move {
            while let Some(channel_data) = state_rx.next().await {
                match channel_data {
                    ChannelSend::LocationUpdate(location) => {
                        let moved = has_moved(radio_station.read().device_location, location);

                        if moved {
                            radio_station
                                .write_channel(DataChannel::LocationUpdate)
                                .device_location = Some(location);
                        }
                    }
                    ChannelSend::LocationEnabledUpdate(enabled) => {
                        radio_station
                            .write_channel(DataChannel::LocationEnabledUpdate)
                            .is_location_enabled = enabled;
                    }
                }
            }
        })
        .with_window(
            WindowConfig::new(app)
                .with_root_context(radio_station)
                .with_size(420.0, 900.0)
                .with_custom_scale_factor(if cfg!(feature = "scaled") { 2.375 } else { 1.0 })
                .with_decorations(false)
                .with_icon_bytes(include_bytes!("assets/logo.png")),
        )
}

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub enum AppState {
    LocationDisabled,
    WitingForLocation,
    LocationError(String),
}

/// Asks the user to download the timetables again; see
/// [`crate::utils::transit::db::Upgrade`].
#[derive(Clone)]
pub struct RebuildRequest {
    /// Whether the saved timetables can be kept for now, with some data left
    /// blank until the next download.
    pub can_wait: bool,
    /// Where the user's answer goes.
    pub answer: futures_channel::mpsc::UnboundedSender<RebuildAnswer>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RebuildAnswer {
    DownloadNow,
    Later,
}

/// A download of the timetables the user asked for on the settings page.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum TimetableDownload {
    #[default]
    Idle,
    Requested,
    Running,
    /// Until the settings page is opened again.
    Failed,
}

#[derive(Default, Clone)]
pub struct Data {
    pub transit_data: TransitData,

    pub is_location_enabled: bool,
    /// Where the device is.
    pub device_location: Option<(f64, f64)>,
    /// Where the app takes the user to be: the device's location, or the fixed
    /// one set in developer mode.
    pub location: Option<(f64, f64)>,

    /// Favourite stop ids, in the order they were added.
    pub favourites: Vec<String>,

    /// What the user chose on the settings page.
    pub settings: crate::utils::settings::Settings,

    /// What is typed in the search box, kept across tab switches.
    pub search_query: String,
    /// The ids of the expanded search results, whose departures are loaded.
    pub opened_stops: Vec<String>,

    pub state: Option<AppState>,

    /// Set while loading the timetables fails and is being retried.
    pub timetables_failed: bool,

    /// Set while the user is asked to download the timetables again, because
    /// the saved ones can't be fully updated to this version of the app.
    pub timetable_rebuild: Option<RebuildRequest>,

    /// Epoch seconds, republished once per second by `use_ticker`. Countdowns
    /// derive their remaining time from this rather than each keeping a timer.
    pub now: i64,
    /// Epoch seconds at which `transit_data.departures` was fetched, so a row
    /// can tell how much of its `until` has already elapsed.
    pub departures_fetched_at: i64,

    /// Set when the last download failed, live departures or announcements,
    /// and cleared by the next one that works.
    pub offline: bool,
    /// Set when the last check for newer timetables failed, so the saved ones
    /// might be outdated, and cleared by the next one that works.
    pub timetable_unconfirmed: bool,

    /// How the download started on the settings page is going.
    pub timetable_download: TimetableDownload,

    /// The earlier session whose log the logs page shows, or `None` for this
    /// session's.
    pub shown_log: Option<std::path::PathBuf>,

    /// Set after an update, until the user opens what's new or chooses later.
    pub whats_new: bool,

    /// The notices last loaded, for the unread count on the Notices tab.
    /// `None` until they first load.
    pub notices: Option<Vec<crate::utils::notices::Notice>>,

    pub state_tx: Option<futures_channel::mpsc::UnboundedSender<ChannelSend>>,
}

#[derive(PartialEq, Eq, Clone, Debug, Hash)]
#[allow(dead_code, clippy::enum_variant_names)]
pub enum DataChannel {
    NoUpdate,
    StopsUpdate,
    StopsRadiusUpdate,
    StopsDistancesUpdate(String),
    DeparturesUpdate,
    DepartureUpdate(String),
    LocationUpdate,
    LocationEnabledUpdate,
    FavouritesUpdate,
    SearchUpdate,
    ErrorStateUpdate,
    TimetablesUpdate,
    StateUpdate,
    TickUpdate,
    OfflineUpdate,
    NoticesUpdate,
    SettingsUpdate,
    TimetableDownloadUpdate,
    ShownLogUpdate,
}

impl RadioChannel<Data> for DataChannel {}

#[allow(dead_code)]
pub enum ChannelSend {
    LocationUpdate((f64, f64)),
    LocationEnabledUpdate(bool),
}

#[cfg(test)]
mod tests {
    use super::has_moved;

    #[test]
    fn small_moves_are_not_published() {
        let here = (59.437, 24.7536);
        assert!(has_moved(None, here), "the first fix always is");
        assert!(!has_moved(Some(here), here));
        // 0.00005° of latitude is about 5.6 m, 0.0001° about 11 m.
        assert!(!has_moved(Some(here), (here.0 + 0.00005, here.1)));
        assert!(has_moved(Some(here), (here.0 + 0.0001, here.1)));
    }
}
