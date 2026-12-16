use freya::{prelude::*, radio::use_radio};

use crate::{
    components::{Loader, StopComponent},
    launch_config::{AppState, DataChannel},
    utils::language::tr,
};

#[derive(PartialEq)]
pub struct Timetable {}
impl Component for Timetable {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::StopsRadiusUpdate);
        // `state` is published on its own channel, and `use_radio` only
        // subscribes to the channel it is given, so take an explicit slice.
        // Without it the loading message never repaints on its own.
        let state = radio.slice(DataChannel::StateUpdate, |s| &s.state);
        let timetables_failed = radio.slice(DataChannel::StateUpdate, |s| &s.timetables_failed);

        let is_empty = radio.read().transit_data.stops_radius.is_empty();

        rect()
            .width(Size::Fill)
            .height(Size::Fill)
            .child(if is_empty {
                let state = state.read().clone();
                // Without timetables there is nothing to show, whatever the
                // location state, so that message goes first.
                let message = timetables_failed
                    .read()
                    .then(|| tr!("timetables-failed"))
                    .or(state.map(|state| match state {
                        AppState::LocationDisabled => tr!("location-disabled"),
                        AppState::WitingForLocation => tr!("waiting-for-location"),
                        AppState::LocationError(e) => tr!("location-error", error: e),
                    }));
                rect()
                    .expanded()
                    .center()
                    .child(Loader)
                    .maybe_child(message.map(|message| {
                        rect()
                            .padding((8.0, 0.0, 0.0, 0.0))
                            .color(Color::WHITE)
                            .child(label().text(message))
                            .into_element()
                    }))
                    .into_element()
            } else {
                let stops: Vec<StopComponent> = radio
                    .read()
                    .transit_data
                    .stops_radius
                    .iter()
                    .map(|stop_radius| StopComponent::new(stop_radius.clone()).nearby())
                    .collect();

                ScrollView::new()
                    .width(Size::Fill)
                    .height(Size::Fill)
                    .child(rect().padding((4.0, 0.0, 0.0, 0.0)).children(stops))
                    .into_element()
            })
    }
}
