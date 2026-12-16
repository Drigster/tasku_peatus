use freya::{
    prelude::*,
    radio::{IntoWritable, use_radio},
    router::RouterContext,
};

use crate::{
    components::{card_shadow, input_keys},
    launch_config::DataChannel,
    pages::change_settings,
    utils::settings::FixedPlace,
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

        let (background, color) = {
            let theme = theme.read();
            (theme.colors.primary, theme.colors.text_primary)
        };
        rect()
            .expanded()
            .padding(8.0)
            .spacing(8.0)
            .child(field("Latitude", "59.4370", latitude, background, color))
            .child(field("Longitude", "24.7536", longitude, background, color))
            .child(
                label()
                    .width(Size::Fill)
                    .font_size(13.0)
                    .color(Color::WHITE)
                    .text("You can also paste both, latitude first, into either field."),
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
                            .text("Use this location"),
                    ),
            )
    }
}

fn field(
    name: &'static str,
    example: &'static str,
    value: State<String>,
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
            Input::new(value.into_writable())
                .placeholder(example)
                .on_pre_key_down(input_keys)
                .width(Size::Fill)
                .padding(Gaps::new(14.0, 12.0, 14.0, 12.0))
                .corner_radius(6.0)
                .background(background)
                .focus_background(background)
                .color(color)
                .placeholder_color(PLACEHOLDER_COLOR)
                .border_fill(Color::TRANSPARENT)
                .focus_border_fill(Color::from_rgb(30, 110, 160)),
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

/// Two numbers with decimal points. Without them, "59,437" could be one number
/// with a decimal comma.
fn parse_pair(text: &str) -> Option<(f64, f64)> {
    let parts: Vec<&str> = text
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    match parts.as_slice() {
        [lat, lon] if lat.contains('.') && lon.contains('.') => {
            Some((parse_degrees(lat)?, parse_degrees(lon)?))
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
