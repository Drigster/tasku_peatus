use freya::{prelude::*, radio::use_radio};

use crate::{
    components::card_shadow,
    launch_config::{DataChannel, RebuildAnswer},
};

/// Asks the user to download the timetables again, while the saved ones
/// can't be fully updated to this version of the app. Where the developer
/// marked the missing data as optional, the user can also choose later.
#[derive(PartialEq)]
pub struct RebuildPrompt;
impl Component for RebuildPrompt {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::StateUpdate);
        let theme = use_theme();
        let request = radio.read().timetable_rebuild.clone();
        let (primary, text_primary) = {
            let theme = theme.read();
            (theme.colors.primary, theme.colors.text_primary)
        };

        rect().width(Size::Fill).map(request, |el, request| {
            let (title, text) = if request.can_wait {
                (
                    "New timetable data available",
                    "Download the timetables again to get it, or keep using the saved ones \
                     for now. It is added with the next timetable update.",
                )
            } else {
                (
                    "Timetables need downloading again",
                    "The saved timetables can't be updated to this version of the app. \
                     Download them again to see departures.",
                )
            };
            let later = request.answer.clone();
            let now = request.answer;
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
                            .text(title),
                    )
                    .child(paragraph().font_size(14.0).span(text))
                    .child(
                        rect()
                            .width(Size::Fill)
                            .horizontal()
                            .main_align(Alignment::End)
                            .spacing(8.0)
                            .maybe(request.can_wait, |el| {
                                el.child(prompt_button("Later", None, move || {
                                    let _ = later.unbounded_send(RebuildAnswer::Later);
                                }))
                            })
                            .child(prompt_button(
                                "Download",
                                Some(text_primary.with_a(40)),
                                move || {
                                    let _ = now.unbounded_send(RebuildAnswer::DownloadNow);
                                },
                            )),
                    ),
            )
        })
    }
}

pub(crate) fn prompt_button(
    text: &'static str,
    background: Option<Color>,
    on_press: impl Fn() + 'static,
) -> Element {
    rect()
        .padding((8.0, 16.0))
        .corner_radius(6.0)
        .map(background, |el, background| el.background(background))
        .on_press(move |_| on_press())
        .child(label().font_weight(FontWeight::MEDIUM).text(text))
        .into_element()
}
