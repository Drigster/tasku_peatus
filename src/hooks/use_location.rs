use freya::{prelude::*, radio::Radio};

use crate::{
    launch_config::{AppState, Data, DataChannel},
    location::{Backend, LocationBackend, LocationEvents},
};

pub fn use_location(radio: &Radio<Data, DataChannel>) {
    let is_location_enabled = radio.slice(DataChannel::LocationEnabledUpdate, |s| {
        &s.is_location_enabled
    });
    let device_location = radio.slice(DataChannel::LocationUpdate, |s| &s.device_location);
    let mut location = radio.slice_mut(DataChannel::LocationUpdate, |s| &mut s.location);
    let settings = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings);
    let state_tx = radio.read().state_tx.clone().unwrap();
    let mut state = radio.slice_mut(DataChannel::StateUpdate, |s| &mut s.state);

    let mut is_loading = use_state(|| true);

    use_side_effect({
        let settings = settings.clone();
        move || {
            let fixed = settings.read().fixed_location();
            // Ends the read before the write: both borrow the same data.
            let device = *device_location.read();
            location.set_if_modified(fixed.or(device));
        }
    });

    let location = radio.slice(DataChannel::LocationUpdate, |s| &s.location);
    use_side_effect(move || {
        if !is_loading() {
            // Guarded write: this effect reruns on every location update, and an
            // unconditional write dirties every `StateUpdate` subscriber.
            let is_fixed = settings.read().fixed_location().is_some();
            let new_state = if !*is_location_enabled.read() && !is_fixed {
                Some(AppState::LocationDisabled)
            } else if location.read().is_none() {
                Some(AppState::WitingForLocation)
            } else {
                None
            };

            if *state.peek() != new_state {
                match &new_state {
                    Some(AppState::LocationDisabled) => log::info!("Waiting: location is off"),
                    Some(AppState::WitingForLocation) => log::info!("Waiting for a location fix"),
                    Some(AppState::LocationError(e)) => log::warn!("Location error: {e}"),
                    None => log::info!("Location available"),
                }
            }
            state.set_if_modified(new_state);
        }
    });

    use_hook(move || {
        spawn(Backend::run(LocationEvents::new(state_tx)));
        is_loading.set(false);
    });
}
