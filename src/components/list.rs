//! The rows of the More and Settings pages.

use std::borrow::Cow;

use freya::{icons::lucide, prelude::*};

use crate::components::card_shadow;

/// Colour of a row's value and the icon at its end.
const FAINT: Color = Color::from_rgb(90, 90, 90);

/// A card of rows with a line between them.
#[derive(PartialEq)]
pub struct ListCard(pub Vec<Element>);

impl Component for ListCard {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let (background, color) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Primary),
                theme.color(ColorRole::TextPrimary),
            )
        };
        let mut card = rect()
            .width(Size::Fill)
            .corner_radius(6.0)
            .shadow(card_shadow())
            .background(background)
            .color(color);
        for (i, row) in self.0.iter().enumerate() {
            card = card
                .maybe_child((i > 0).then(|| {
                    rect()
                        .width(Size::Fill)
                        .height(Size::px(1.0))
                        .background(Color::BLACK.with_a(30))
                }))
                .child(row.clone());
        }
        card
    }
}

/// One line of a [`ListCard`]: an icon if it has one, its name, its value if
/// it has one, and an icon at the end, such as for what pressing it does.
pub fn list_row(
    icon: Option<Bytes>,
    name: impl Into<Cow<'static, str>>,
    value: Option<Cow<'static, str>>,
    end_icon: Option<Bytes>,
    on_press: impl Fn() + 'static,
) -> Element {
    row(icon, name, on_press)
        .maybe_child(value.map(|value| label().font_size(14.0).color(FAINT).text(value)))
        .maybe_child(end_icon.map(|icon| row_icon(icon, 18.0, FAINT)))
        .into_element()
}

/// A [`list_row`] for one of several options, with a tick on the selected one.
pub fn list_option_row(
    name: impl Into<Cow<'static, str>>,
    selected: bool,
    on_press: impl Fn() + 'static,
) -> Element {
    rect()
        .width(Size::Fill)
        .font_weight(if selected {
            FontWeight::BOLD
        } else {
            FontWeight::MEDIUM
        })
        .child(row(None, name, on_press).maybe_child(
            selected.then(|| row_icon(lucide::check(), 20.0, SELECTED_COLOR).stroke_width(3.0)),
        ))
        .into_element()
}

/// Colour of the tick on the selected option.
const SELECTED_COLOR: Color = Color::from_rgb(20, 110, 160);

/// Colour of a switch that is on.
const ON_COLOR: Color = Color::from_rgb(49, 161, 218);

/// A [`list_row`] with a switch at the end. Pressing anywhere on it switches.
pub fn list_toggle_row(
    icon: Option<Bytes>,
    name: impl Into<Cow<'static, str>>,
    on: bool,
    on_press: impl Fn() + 'static,
) -> Element {
    row(icon, name, on_press)
        .child(
            rect()
                .width(Size::px(44.0))
                .height(Size::px(26.0))
                .padding(3.0)
                .corner_radius(13.0)
                .background(if on {
                    ON_COLOR
                } else {
                    Color::BLACK.with_a(90)
                })
                .cross_align(if on { Alignment::End } else { Alignment::Start })
                .child(
                    rect()
                        .width(Size::px(20.0))
                        .height(Size::px(20.0))
                        .corner_radius(10.0)
                        .background(Color::WHITE),
                ),
        )
        .into_element()
}

/// The part every row has: its icon and name, with room after them.
fn row(
    icon: Option<Bytes>,
    name: impl Into<Cow<'static, str>>,
    on_press: impl Fn() + 'static,
) -> Rect {
    rect()
        .width(Size::Fill)
        .height(Size::px(56.0))
        .padding((0.0, 14.0))
        .horizontal()
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(14.0)
        .on_press(move |_| on_press())
        .maybe_child(icon.map(|icon| row_icon(icon, 22.0, Color::BLACK)))
        .child(
            label()
                .width(Size::flex(1.0))
                .font_size(16.0)
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .text(name),
        )
}

fn row_icon(icon: Bytes, size: f32, color: Color) -> SvgViewer {
    SvgViewer::new(icon)
        .color(color)
        .width(Size::px(size))
        .height(Size::px(size))
}

/// The name above a card of related rows.
pub fn section_title(name: String) -> Element {
    rect()
        .padding((4.0, 6.0, 0.0, 6.0))
        .child(
            label()
                .font_size(14.0)
                .font_weight(FontWeight::MEDIUM)
                .color(Color::WHITE)
                .text(name),
        )
        .into_element()
}
