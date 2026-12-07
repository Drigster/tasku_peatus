use freya::{icons::lucide, prelude::*, radio::use_radio};

use crate::{
    components::{FLOATING_LAYER, card_shadow, prompt_button},
    launch_config::DataChannel,
    layouts::BOTTOM_BAR_HEIGHT,
};

/// Says the app is offline, above the bottom bar on every page, like the
/// update prompt. Hiding it shrinks it to one line there, which opens it
/// again when tapped; going back online resets it.
#[derive(PartialEq)]
pub struct OfflinePrompt;
impl Component for OfflinePrompt {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let radio = use_radio(DataChannel::OfflineUpdate);
        let offline = radio.slice(DataChannel::OfflineUpdate, |s| &s.offline);
        let mut collapsed = use_state(|| false);
        let secondary = theme.read().colors.secondary;
        let is_offline = *offline.read();

        // Back online resets it, so the next time it opens in full.
        use_side_effect(move || {
            if !*offline.read() && *collapsed.peek() {
                collapsed.set(false);
            }
        });

        let floating = rect()
            .position(Position::new_absolute().bottom(BOTTOM_BAR_HEIGHT).left(0.0))
            .width(Size::Fill)
            .layer(Layer::Relative(FLOATING_LAYER));

        if !is_offline {
            return floating;
        }

        if *collapsed.read() {
            return floating.child(
                rect()
                    .width(Size::Fill)
                    .padding((4.0, 12.0))
                    .horizontal()
                    .content(Content::Flex)
                    .cross_align(Alignment::Center)
                    .spacing(6.0)
                    .background(Color::WHITE)
                    .border(Border::new().fill(secondary).width(1.0))
                    .color(Color::BLACK)
                    .on_press(move |_| collapsed.set(false))
                    .child(
                        SvgViewer::new(lucide::wifi_off())
                            .width(Size::px(14.0))
                            .height(Size::px(14.0)),
                    )
                    .child(
                        label()
                            .width(Size::flex(1.0))
                            .font_size(13.0)
                            .max_lines(1)
                            .text("Offline · showing saved data"),
                    )
                    .child(
                        SvgViewer::new(lucide::chevron_up())
                            .width(Size::px(14.0))
                            .height(Size::px(14.0)),
                    ),
            );
        }

        floating.padding(8.0).child(
            rect()
                .width(Size::Fill)
                .padding(12.0)
                .spacing(10.0)
                .corner_radius(6.0)
                .background(Color::WHITE)
                .border(Border::new().fill(secondary).width(2.0))
                .shadow(card_shadow())
                .color(Color::BLACK)
                .child(
                    label()
                        .font_size(16.0)
                        .font_weight(FontWeight::MEDIUM)
                        .text("You're offline"),
                )
                .child(paragraph().font_size(14.0).span(
                    "Showing the saved timetables and announcements. Live departures come back once you're online.",
                ))
                .child(
                    rect()
                        .width(Size::Fill)
                        .horizontal()
                        .main_align(Alignment::End)
                        .child(prompt_button("Hide", None, move || {
                            let mut collapsed = collapsed;
                            collapsed.set(true);
                        })),
                ),
        )
    }
}
