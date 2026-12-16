//! Platform location backends behind one interface.
//!
//! Each backend reports through [`LocationEvents`]; `use_location` starts
//! whichever [`Backend`] the build targets and turns the events into app state.

#[cfg(target_os = "android")]
mod android;
#[cfg(all(feature = "geoclue", not(target_os = "android")))]
mod geoclue;
#[cfg(all(not(feature = "geoclue"), not(target_os = "android")))]
mod mock;

use futures_channel::mpsc::UnboundedSender;

use crate::launch_config::ChannelSend;

#[cfg(target_os = "android")]
pub type Backend = android::AndroidLocation;
#[cfg(all(feature = "geoclue", not(target_os = "android")))]
pub type Backend = geoclue::GeoClueLocation;
#[cfg(all(not(feature = "geoclue"), not(target_os = "android")))]
pub type Backend = mock::MockLocation;

pub trait LocationBackend {
    /// Starts the backend and reports through `events` until the app exits.
    ///
    /// Report whether location is available as soon as it's known, so the app
    /// can tell "disabled" apart from "waiting for a fix".
    async fn run(events: LocationEvents);
}

/// Where backends send their results. Cheap to clone into callbacks and tasks.
#[derive(Clone)]
pub struct LocationEvents {
    state_tx: UnboundedSender<ChannelSend>,
}

impl LocationEvents {
    pub fn new(state_tx: UnboundedSender<ChannelSend>) -> Self {
        Self { state_tx }
    }

    /// Location services were switched on or off, or permission was refused.
    pub fn enabled(&self, enabled: bool) {
        log::info!("Location enabled changed: {enabled}");
        let _ = self
            .state_tx
            .unbounded_send(ChannelSend::LocationEnabledUpdate(enabled));
    }

    /// A new fix, with horizontal accuracy in metres.
    pub fn position(&self, lat: f64, lng: f64, accuracy: f32) {
        log::debug!("Location changed: lat={lat}, lng={lng}, accuracy={accuracy}");
        log_position(lat, lng, accuracy);
        let _ = self
            .state_tx
            .unbounded_send(ChannelSend::LocationUpdate((lat, lng)));
    }
}

/// How far the user has to move before the log file records a new position.
/// Fixes come every second or so and jitter by tens of metres.
const LOGGED_MOVE_METERS: f64 = 50.0;

/// The last position written to the log file.
static LAST_LOGGED: std::sync::Mutex<Option<(f64, f64)>> = std::sync::Mutex::new(None);

/// Records the first fix and then every move of more than
/// [`LOGGED_MOVE_METERS`], not every fix.
fn log_position(lat: f64, lng: f64, accuracy: f32) {
    let Ok(mut last) = LAST_LOGGED.lock() else {
        return;
    };
    let moved = match *last {
        None => {
            log::info!("First location fix: {lat:.5}, {lng:.5} (±{accuracy:.0} m)");
            true
        }
        Some((last_lat, last_lng)) => {
            let meters = distance_meters(last_lat, last_lng, lat, lng);
            if meters > LOGGED_MOVE_METERS {
                log::info!("Moved {meters:.0} m to {lat:.5}, {lng:.5} (±{accuracy:.0} m)");
                true
            } else {
                false
            }
        }
    };
    if moved {
        *last = Some((lat, lng));
    }
}

/// Distance in metres, flat-earth: plenty for tens of metres.
pub fn distance_meters(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let dy = (lat2 - lat1) * 111_320.0;
    let dx = (lng2 - lng1) * 111_320.0 * lat1.to_radians().cos();
    (dx * dx + dy * dy).sqrt()
}
