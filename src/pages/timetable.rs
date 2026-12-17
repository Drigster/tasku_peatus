use freya::{prelude::*, radio::use_radio};

use crate::{
    components::{Loader, StopComponent, prompt_button},
    hooks::{FIND_CLOSEST_MAX_METERS, wider_radius},
    launch_config::{AppState, DataChannel},
    utils::{language::tr, transit::FindClosest},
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

        let distance = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.nearby.distance);

        let is_empty = radio.read().transit_data.stops_radius.is_empty();
        let none_nearby = is_empty
            && radio.read().transit_data.nearby_looked_up
            && state.read().is_none()
            && !*timetables_failed.read();
        let widened = match radio.read().transit_data.find_closest {
            FindClosest::Found { radius } => Some(radius),
            _ => None,
        };

        rect()
            .width(Size::Fill)
            .height(Size::Fill)
            .child(if none_nearby {
                NoStopsNearby.into_element()
            } else if is_empty {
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
                    .map(widened, |el, radius| {
                        el.child(
                            rect()
                                .width(Size::Fill)
                                .padding((10.0, 12.0, 4.0, 12.0))
                                .color(Color::WHITE)
                                .child(paragraph().font_size(14.0).span(tr!(
                                    "closest-stops",
                                    nearby: distance_text(distance.read().meters()),
                                    distance: distance_text(radius),
                                ))),
                        )
                    })
                    .child(rect().padding((4.0, 0.0, 0.0, 0.0)).children(stops))
                    .into_element()
            })
    }
}

/// Says that no stops are nearby and offers to find the closest ones.
#[derive(PartialEq)]
struct NoStopsNearby;
impl Component for NoStopsNearby {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::StopsRadiusUpdate);
        let distance = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.nearby.distance);
        let nearby = distance.read().meters();
        let find = radio.read().transit_data.find_closest;
        // Found ones are still being looked up.
        let searching = match find {
            FindClosest::Searching { radius } | FindClosest::Found { radius } => Some(radius),
            FindClosest::Idle | FindClosest::NotFound { .. } => None,
        };
        let message = match (searching, find) {
            (Some(radius), _) => tr!("searching-within", distance: distance_text(radius)),
            (None, FindClosest::NotFound { .. }) => {
                tr!("no-stops-within", distance: distance_text(FIND_CLOSEST_MAX_METERS))
            }
            (None, _) => tr!("no-stops-within", distance: distance_text(nearby)),
        };

        rect()
            .expanded()
            .center()
            .padding(16.0)
            .spacing(12.0)
            .color(Color::WHITE)
            .maybe(searching.is_some(), |el| el.child(Loader))
            .child(
                label()
                    .width(Size::Fill)
                    .text_align(TextAlign::Center)
                    .text(message),
            )
            .maybe(find == FindClosest::Idle, |el| {
                el.child(prompt_button(
                    tr!("find-closest"),
                    Some(Color::WHITE.with_a(40)),
                    move || {
                        log::info!("Closest stops: searching");
                        let mut radio = radio;
                        radio.write().transit_data.find_closest = FindClosest::Searching {
                            radius: wider_radius(nearby),
                        };
                    },
                ))
            })
    }
}

/// `meters` as "450 m", or "1.5 km" from a kilometre on.
fn distance_text(meters: f64) -> String {
    if meters < 1000.0 {
        return tr!("meters", count: meters);
    }
    let tenths = (meters / 100.0).round() as u32;
    tr!("kilometers", whole: tenths / 10, tenth: tenths % 10)
}
