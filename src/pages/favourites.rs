use freya::{prelude::*, radio::use_radio};

use crate::{
    components::{Loader, StopComponent},
    launch_config::DataChannel,
    utils::language::tr,
};

/// The favourite stops wherever the user is, nearest first, as the same cards
/// the nearby page shows.
#[derive(PartialEq)]
pub struct Favourites;

impl Component for Favourites {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::FavouritesUpdate);
        let ready = radio.slice(DataChannel::StopsUpdate, |s| {
            &s.transit_data.timetable_ready
        });
        let timetables_failed = radio.slice(DataChannel::StateUpdate, |s| &s.timetables_failed);

        let data = radio.read();
        let stops = &data.transit_data.favourite_stops;

        let content = if !*ready.read() {
            centred(
                Some(Loader.into_element()),
                timetables_failed.read().then(|| tr!("timetables-failed")),
            )
        } else if data.favourites.is_empty() {
            centred(None, Some(tr!("no-favourites")))
        } else if stops.is_empty() {
            centred(None, Some(tr!("favourites-missing")))
        } else {
            ScrollView::new()
                .width(Size::Fill)
                .height(Size::Fill)
                .child(
                    rect().padding((4.0, 0.0, 0.0, 0.0)).children(
                        stops
                            .iter()
                            .map(|stop| StopComponent::new(stop.clone()).into_element()),
                    ),
                )
                .into_element()
        };

        rect().width(Size::Fill).height(Size::Fill).child(content)
    }
}

/// A loader and/or a message in the middle of the page.
fn centred(loader: Option<Element>, message: Option<String>) -> Element {
    rect()
        .expanded()
        .center()
        .maybe_child(loader)
        .maybe_child(message.map(|message| {
            rect()
                .width(Size::Fill)
                .padding((8.0, 16.0, 0.0, 16.0))
                .color(Color::WHITE)
                .child(
                    label()
                        .width(Size::Fill)
                        .text_align(TextAlign::Center)
                        .text(message),
                )
                .into_element()
        }))
        .into_element()
}
