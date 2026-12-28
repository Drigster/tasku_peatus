use std::rc::Rc;

use freya::{
    clipboard::Clipboard, icons::lucide, prelude::*, radio::use_radio, router::RouterContext,
};

use crate::{
    components::{card_shadow, input_keys},
    launch_config::DataChannel,
    pages::change_settings,
    utils::{language::tr, settings::FixedPlace},
};

const PLACEHOLDER_COLOR: Color = Color::from_rgb(110, 110, 110);

/// Where the coordinates of the custom fixed location are typed. A page rather
/// than a sheet, so the fields are at the top, clear of the keyboard.
#[derive(PartialEq)]
pub struct CustomLocation;

impl Component for CustomLocation {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let radio = use_radio(DataChannel::SettingsUpdate);
        let settings = radio.slice_mut(DataChannel::SettingsUpdate, |s| &mut s.settings);
        let saved = settings.peek().custom_location;
        let latitude = use_state(|| saved.map(|(lat, _)| lat.to_string()).unwrap_or_default());
        let longitude = use_state(|| saved.map(|(_, lon)| lon.to_string()).unwrap_or_default());

        use_hook(|| log::info!("Opened the custom location page"));

        let location = parse_location(&latitude.read(), &longitude.read());
        let save = move || {
            let Some(location) = location else {
                return;
            };
            log::info!("Fixed location set to Custom");
            change_settings(&settings, |s| {
                s.custom_location = Some(location);
                s.fixed_place = Some(FixedPlace::Custom);
            });
            RouterContext::get().go_back();
        };

        // Both coordinates pasted into one field go to the field of each.
        let fill = move |mut field: State<String>, text: String, pasted: bool| {
            let (mut latitude, mut longitude) = (latitude, longitude);
            match split_pair(&text) {
                Some((lat, lon)) if pasted => {
                    latitude.set(lat.to_string());
                    longitude.set(lon.to_string());
                }
                _ => field.set(text),
            }
        };

        let (background, color) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Primary),
                theme.color(ColorRole::TextPrimary),
            )
        };
        rect()
            .expanded()
            .padding(8.0)
            .spacing(8.0)
            .child(field(
                tr!("latitude"),
                "59.4370",
                latitude,
                fill,
                background,
                color,
            ))
            .child(field(
                tr!("longitude"),
                "24.7536",
                longitude,
                fill,
                background,
                color,
            ))
            .child(
                label()
                    .width(Size::Fill)
                    .font_size(13.0)
                    .color(Color::WHITE)
                    .text(tr!("paste-hint")),
            )
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::px(48.0))
                    .margin((8.0, 0.0, 0.0, 0.0))
                    .center()
                    .corner_radius(6.0)
                    .background(background)
                    .color(color)
                    .shadow(card_shadow())
                    // Faint until there is a location to use.
                    .opacity(if location.is_some() { 1.0 } else { 0.5 })
                    .on_press(move |_| save())
                    .child(
                        label()
                            .font_size(16.0)
                            .font_weight(FontWeight::MEDIUM)
                            .text(tr!("use-location")),
                    ),
            )
    }
}

fn field(
    name: String,
    example: &'static str,
    value: State<String>,
    fill: impl Fn(State<String>, String, bool) + Copy + 'static,
    background: Color,
    color: Color,
) -> Element {
    rect()
        .width(Size::Fill)
        .spacing(4.0)
        .font_size(16.0)
        .child(
            label()
                .font_size(14.0)
                .font_weight(FontWeight::MEDIUM)
                .color(Color::WHITE)
                .text(name),
        )
        .child(
            rect()
                .width(Size::Fill)
                .horizontal()
                .content(Content::Flex)
                .cross_align(Alignment::Center)
                .spacing(8.0)
                .child(
                    Input::new(WritableSetter::new(value, move |text: String| {
                        let pasted = is_paste(&value.peek(), &text);
                        fill(value, text, pasted);
                    }))
                    .placeholder(example)
                    .on_pre_key_down(input_keys)
                    .width(Size::flex(1.0))
                    .padding(Gaps::new(14.0, 12.0, 14.0, 12.0))
                    .corner_radius(6.0)
                    .background(background)
                    .focus_background(background)
                    .color(color)
                    .placeholder_color(PLACEHOLDER_COLOR)
                    .border_fill(Color::TRANSPARENT)
                    .focus_border_fill(Color::from_rgb(30, 110, 160)),
                )
                .child(paste_button(
                    move |text| fill(value, text, true),
                    background,
                    color,
                )),
        )
        .into_element()
}

/// Passes on the text on the clipboard, to replace what is in the field: Freya's fields
/// have no menu to paste from on a phone. Beside the field, not in it, where
/// pressing it would open the keyboard.
fn paste_button(on_paste: impl Fn(String) + 'static, background: Color, color: Color) -> Element {
    let on_paste = Rc::new(on_paste);
    rect()
        .width(Size::px(48.0))
        .height(Size::px(48.0))
        .center()
        .corner_radius(6.0)
        .background(background)
        .on_press(move |_| {
            let read = Clipboard::get_text();
            let on_paste = on_paste.clone();
            spawn(async move {
                match read.await {
                    Ok(text) => on_paste(text.trim().to_string()),
                    Err(e) => log::warn!("Could not paste: {e}"),
                }
            });
        })
        .child(
            SvgViewer::new(lucide::clipboard_paste())
                .color(color)
                .width(Size::px(22.0))
                .height(Size::px(22.0)),
        )
        .into_element()
}

/// The `(lat, lon)` typed, if it is a place on Earth. Either field can hold
/// both, the way map apps copy them: "59.4370, 24.7536".
fn parse_location(latitude: &str, longitude: &str) -> Option<(f64, f64)> {
    let (lat, lon) = parse_pair(latitude)
        .or_else(|| parse_pair(longitude))
        .or_else(|| Some((parse_degrees(latitude)?, parse_degrees(longitude)?)))?;
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

/// Whether a field going from `old` to `new` was pasted into, with Ctrl+V or
/// from the keyboard's own clipboard: typing adds one character at a time.
fn is_paste(old: &str, new: &str) -> bool {
    new.chars().count() > old.chars().count() + 1
}

fn parse_pair(text: &str) -> Option<(f64, f64)> {
    let (lat, lon) = split_pair(text)?;
    Some((parse_degrees(lat)?, parse_degrees(lon)?))
}

/// Two numbers with decimal points. Without them, "59,437" could be one number
/// with a decimal comma.
fn split_pair(text: &str) -> Option<(&str, &str)> {
    let parts: Vec<&str> = text
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    match parts.as_slice() {
        [lat, lon] if [lat, lon].iter().all(|part| part.contains('.')) => {
            parse_degrees(lat).and(parse_degrees(lon))?;
            Some((lat, lon))
        }
        _ => None,
    }
}

/// A number with a decimal point or comma.
fn parse_degrees(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse()
        .ok()
        .filter(|degrees: &f64| degrees.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Option<(f64, f64)> = Some((59.437, 24.7536));

    #[test]
    fn coordinates_are_read_from_both_fields() {
        assert_eq!(parse_location("59.437", "24.7536"), PLACE);
        assert_eq!(parse_location(" 59,437 ", "24,7536"), PLACE);
        assert_eq!(parse_location("-33", "151.2"), Some((-33.0, 151.2)));
    }

    #[test]
    fn both_can_be_pasted_into_either_field() {
        assert_eq!(parse_location("59.437, 24.7536", ""), PLACE);
        assert_eq!(parse_location("59.437 24.7536", "1"), PLACE);
        assert_eq!(parse_location("", "59.437,24.7536"), PLACE);
    }

    #[test]
    fn a_pasted_pair_is_split_as_written() {
        for text in ["59.4370, 24.7536", "59.4370;24.7536", "59.4370 24.7536"] {
            assert_eq!(split_pair(text), Some(("59.4370", "24.7536")), "{text}");
        }
        for text in [
            "59.4370",
            "59,4370",
            "59.4370, 24",
            "Viru 2.5, 3.5",
            "a.b, c.d",
        ] {
            assert_eq!(split_pair(text), None, "{text}");
        }
    }

    #[test]
    fn typing_is_not_pasting() {
        assert!(!is_paste("59.4370, 24.", "59.4370, 24.7"));
        assert!(!is_paste("59.4370", "59.437"));
        assert!(is_paste("", "59.4370, 24.7536"));
    }

    #[test]
    fn anything_else_is_no_location() {
        for (lat, lon) in [
            ("", ""),
            ("59.437", ""),
            ("", "24.7536"),
            ("north", "24.7536"),
            ("91", "24"),
            ("59", "181"),
            ("NaN", "24"),
            ("inf", "24"),
            ("59.4.3", "24"),
        ] {
            assert_eq!(parse_location(lat, lon), None, "{lat} / {lon}");
        }
    }
}
