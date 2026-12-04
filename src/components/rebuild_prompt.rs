use freya::{prelude::*, radio::use_radio};

use crate::{components::card_shadow, launch_config::DataChannel};

/// Asks the user to download the timetables again, while the saved ones
/// can't be updated to this version of the app.
#[derive(PartialEq)]
pub struct RebuildPrompt;
impl Component for RebuildPrompt {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::StateUpdate);
        let theme = use_theme();
        let agree = radio.read().timetable_rebuild.clone();
        let (primary, text_primary) = {
            let theme = theme.read();
            (theme.colors.primary, theme.colors.text_primary)
        };

        rect().width(Size::Fill).map(agree, |el, agree| {
            el.padding(8.0).child(
                rect()
                    .width(Size::Fill)
                    .padding(12.0)
                    .spacing(10.0)
                    .corner_radius(6.0)
                    .background(primary)
                    .shadow(card_shadow())
                    .color(text_primary)
                    .child(
                        label()
                            .font_size(16.0)
                            .font_weight(FontWeight::MEDIUM)
                            .text("Timetables need downloading again"),
                    )
                    .child(paragraph().font_size(14.0).span(
                        "The saved timetables can't be updated to this version of the \
                             app. Download them again to see departures.",
                    ))
                    .child(
                        rect().width(Size::Fill).cross_align(Alignment::End).child(
                            rect()
                                .padding((8.0, 16.0))
                                .corner_radius(6.0)
                                .background(text_primary.with_a(40))
                                .on_press(move |_| {
                                    let _ = agree.unbounded_send(());
                                })
                                .child(label().font_weight(FontWeight::MEDIUM).text("Download")),
                        ),
                    ),
            )
        })
    }
}
