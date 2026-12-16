use freya::{icons::lucide, prelude::*, radio::use_radio};

use crate::{
    components::{FLOATING_LAYER, card_shadow, prompt_button},
    launch_config::DataChannel,
    layouts::BOTTOM_BAR_HEIGHT,
};

/// What the prompt warns about.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Warning {
    Offline,
    /// The app is online, but couldn't check for a newer timetable.
    Outdated,
}

impl Warning {
    /// The warning to show, one at a time: being offline already means the
    /// timetable can't be checked.
    fn current(offline: bool, timetable_unconfirmed: bool) -> Option<Self> {
        if offline {
            Some(Warning::Offline)
        } else if timetable_unconfirmed {
            Some(Warning::Outdated)
        } else {
            None
        }
    }

    fn icon(self) -> Bytes {
        match self {
            Warning::Offline => lucide::wifi_off(),
            Warning::Outdated => lucide::clock_alert(),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Warning::Offline => "You're offline",
            Warning::Outdated => "Timetable might be outdated",
        }
    }

    fn details(self) -> &'static str {
        match self {
            Warning::Offline => {
                "Showing the saved timetables and announcements. Live departures come back once you're online."
            }
            Warning::Outdated => {
                "Couldn't check for a newer timetable, so the saved one is shown. Underlined times might be wrong."
            }
        }
    }

    /// The one line left when hidden.
    fn short(self) -> &'static str {
        match self {
            Warning::Offline => "Offline · showing saved data",
            Warning::Outdated => "Timetable might be outdated",
        }
    }
}

/// Says the app is offline, or else that the timetable might be outdated,
/// above the bottom bar on every page, like the update prompt. Hiding it
/// shrinks it to one line there, which opens it again when tapped; a change
/// of warning resets it.
#[derive(PartialEq)]
pub struct OfflinePrompt;
impl Component for OfflinePrompt {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let radio = use_radio(DataChannel::OfflineUpdate);
        let offline = radio.slice(DataChannel::OfflineUpdate, |s| &s.offline);
        let unconfirmed = radio.slice(DataChannel::OfflineUpdate, |s| &s.timetable_unconfirmed);
        // The warning that was hidden.
        let mut collapsed = use_state(|| None::<Warning>);
        let secondary = theme.read().colors.secondary;
        let warning = Warning::current(*offline.read(), *unconfirmed.read());

        // Another warning, or none, resets it, so the next one opens in full.
        use_side_effect(move || {
            let warning = Warning::current(*offline.read(), *unconfirmed.read());
            if collapsed.peek().is_some() && *collapsed.peek() != warning {
                collapsed.set(None);
            }
        });

        let floating = rect()
            .position(Position::new_absolute().bottom(BOTTOM_BAR_HEIGHT).left(0.0))
            .width(Size::Fill)
            .layer(Layer::Relative(FLOATING_LAYER));

        let Some(warning) = warning else {
            return floating;
        };

        if *collapsed.read() == Some(warning) {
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
                    .on_press(move |_| collapsed.set(None))
                    .child(
                        SvgViewer::new(warning.icon())
                            .width(Size::px(14.0))
                            .height(Size::px(14.0)),
                    )
                    .child(
                        label()
                            .width(Size::flex(1.0))
                            .font_size(13.0)
                            .max_lines(1)
                            .text(warning.short()),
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
                        .text(warning.title()),
                )
                .child(paragraph().font_size(14.0).span(warning.details()))
                .child(
                    rect()
                        .width(Size::Fill)
                        .horizontal()
                        .main_align(Alignment::End)
                        .child(prompt_button("Hide", None, move || {
                            let mut collapsed = collapsed;
                            collapsed.set(Some(warning));
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_warning_at_a_time_and_offline_comes_first() {
        assert_eq!(Warning::current(false, false), None);
        assert_eq!(Warning::current(false, true), Some(Warning::Outdated));
        assert_eq!(Warning::current(true, false), Some(Warning::Offline));
        assert_eq!(Warning::current(true, true), Some(Warning::Offline));
    }
}
