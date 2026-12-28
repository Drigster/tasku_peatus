//! The trip view: the stops of the trip a departure row describes, opened as
//! an accordion under the row.

use freya::prelude::*;

use crate::{
    components::{DRAWER_LAYER, format_time, shadow_behind},
    utils::language::tr,
    utils::transit::{
        cache::LoadError,
        db::{self, TripRef, TripStop},
    },
};

/// Height of one stop's line.
const LINE_HEIGHT: f32 = 32.0;

/// Stops visible at once; the rest are scrolled to.
pub(crate) const VISIBLE_STOPS: usize = 5;

/// Lateness is marked in this colour.
const DELAY_COLOR: Color = Color::from_rgb(0xb3, 0x5c, 0x00);

/// The drawer under the card, a shade darker than the card.
const DRAWER_COLOR: Color = Color::from_rgb(212, 212, 212);

/// How far the drawer reaches up behind the card, past its rounded corners.
pub(crate) const DRAWER_OVERLAP: f32 = 6.0;

/// Space under the last line, inside the scrolling area, so lines scroll out
/// at the drawer's edge rather than above it.
const DRAWER_BOTTOM: f32 = 6.0;

/// Width of the column with the route line and the stop circles.
const LINE_COLUMN_WIDTH: f32 = 24.0;
const LINE_WIDTH: f32 = 4.0;

/// Alpha of the part of the trip already behind the user's stop.
const PASSED_ALPHA: u8 = 90;

/// Where a stop is on the trip relative to the user's stop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Place {
    /// Already passed: shown greyed out.
    Earlier,
    Here,
    Later,
}

/// One line of the trip view.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TripLine {
    pub(crate) name: String,
    pub(crate) place: Place,
    /// The time, or for the user's stop what the row shows.
    pub(crate) time: String,
    /// `+N` for later stops when the bus is late.
    pub(crate) delay: Option<String>,
}

/// The lines for `stops`, with `here` the user's place in the trip.
/// `here_time` is what the user's stop shows in place of a time, the same as
/// the row, and `ends_here` what it shows if the trip ends there.
pub(crate) fn trip_lines(
    stops: &[TripStop],
    here: TripRef,
    here_time: &str,
    ends_here: &str,
    delay_minutes: Option<u32>,
) -> Vec<TripLine> {
    let last_seq = stops.last().map(|stop| stop.seq);
    stops
        .iter()
        .map(|stop| {
            let place = match stop.seq.cmp(&here.seq) {
                std::cmp::Ordering::Less => Place::Earlier,
                std::cmp::Ordering::Equal => Place::Here,
                std::cmp::Ordering::Greater => Place::Later,
            };
            let time = match place {
                Place::Here if Some(stop.seq) == last_seq => ends_here.to_string(),
                Place::Here => here_time.to_string(),
                _ => format_time(stop.minute),
            };
            TripLine {
                name: stop.name.clone(),
                place,
                time,
                delay: delay_minutes
                    .filter(|_| place == Place::Later)
                    .map(|minutes| format!("+{minutes}")),
            }
        })
        .collect()
}

/// How a stop's circle on the route line is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Marker {
    Stop,
    /// The first or last stop of the trip.
    End,
    /// The user's stop, also when it is an end.
    Here,
}

impl Marker {
    fn diameter(self) -> f32 {
        match self {
            Marker::Stop => 10.0,
            Marker::End => 15.0,
            Marker::Here => 18.0,
        }
    }
}

/// The marker of line `index` of `lines`.
pub(crate) fn marker(lines: &[TripLine], index: usize) -> Marker {
    if lines[index].place == Place::Here {
        Marker::Here
    } else if index == 0 || index + 1 == lines.len() {
        Marker::End
    } else {
        Marker::Stop
    }
}

/// The first line to scroll to: the user's stop at the top, or, near the end
/// of the trip, as far down as the list goes.
pub(crate) fn first_visible(lines: &[TripLine]) -> usize {
    let here = lines
        .iter()
        .position(|line| line.place == Place::Here)
        .unwrap_or(0);
    here.min(lines.len().saturating_sub(VISIBLE_STOPS))
}

#[derive(Clone, PartialEq)]
pub struct TripStops {
    pub(crate) trip: Option<TripRef>,
    /// The route's colour, for the line.
    pub(crate) line_color: Color,
    /// How far the drawer is open, 0 to 100. It slides out from under the
    /// card: the bottom shows first.
    pub(crate) open_percent: f32,
    pub(crate) here_time: String,
    pub(crate) delay_minutes: Option<u32>,
}

impl Component for TripStops {
    /// A new trip gets a new scope, which loads it.
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.trip)
    }

    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut stops = use_state(|| None::<Result<Vec<TripStop>, String>>);
        let mut scroll_controller = use_scroll_controller(ScrollConfig::default);

        let trip = self.trip;
        let here_time = self.here_time.clone();
        let delay_minutes = self.delay_minutes;
        use_hook(move || {
            let Some(trip) = trip else { return };
            spawn(async move {
                let started = std::time::Instant::now();
                let loaded = blocking::unblock(move || -> Result<_, LoadError> {
                    let conn = db::open_reader(&db::path())?;
                    Ok(db::trip_stops(&conn, trip.trip_id)?)
                })
                .await;
                if let Err(e) = &loaded {
                    log::error!("Error loading trip {}: {e}", trip.trip_id);
                }
                if let Ok(loaded) = &loaded {
                    log::info!(
                        "Loaded trip {}: {} stops, the user's is number {}, in {} ms",
                        trip.trip_id,
                        loaded.len(),
                        trip.seq + 1,
                        started.elapsed().as_millis()
                    );
                    let lines = trip_lines(loaded, trip, "", "", None);
                    let top = first_visible(&lines) as f32 * LINE_HEIGHT;
                    scroll_controller.scroll_to_y(top as f64);
                }
                stops.set(Some(loaded.map_err(|e| e.to_string())));
            });
        });

        let (text_primary, here_color) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::TextPrimary),
                theme.color(ColorRole::Secondary),
            )
        };
        let dimmed = text_primary.with_a(110);
        let line_color = self.line_color;
        let passed_color = line_color.with_a(PASSED_ALPHA);

        let lines = match (self.trip, &*stops.read()) {
            (None, _) => Err(tr!("no-trip")),
            (Some(_), None) => Err(tr!("loading")),
            (Some(_), Some(Err(_))) => Err(tr!("trip-failed")),
            (Some(trip), Some(Ok(loaded))) => {
                let lines = trip_lines(loaded, trip, &here_time, &tr!("ends-here"), delay_minutes);
                if lines.is_empty() {
                    Err(tr!("no-trip"))
                } else {
                    Ok(lines)
                }
            }
        };

        let content_height = match &lines {
            Ok(lines) => LINE_HEIGHT * lines.len().min(VISIBLE_STOPS) as f32,
            Err(_) => LINE_HEIGHT,
        };
        let content = match lines {
            Err(text) => rect()
                .width(Size::Fill)
                .height(Size::px(LINE_HEIGHT + DRAWER_OVERLAP + DRAWER_BOTTOM))
                .padding((DRAWER_OVERLAP, 12.0, DRAWER_BOTTOM, 12.0))
                .main_align(Alignment::Center)
                .child(label().color(dimmed).font_size(15.0).text(text))
                .into_element(),
            Ok(lines) => {
                let scrolls = lines.len() > VISIBLE_STOPS;
                // The delay column is there only when the bus is late, so
                // on-time times sit at the right edge.
                let delay_column = lines.iter().any(|line| line.delay.is_some());
                let rows: Vec<Element> = (0..lines.len())
                    .map(|index| {
                        let line = &lines[index];
                        let marker = marker(&lines, index);
                        // The stretch up to the user's stop is behind them.
                        let above = (index > 0).then(|| {
                            if line.place == Place::Later {
                                line_color
                            } else {
                                passed_color
                            }
                        });
                        let below = (index + 1 < lines.len()).then(|| {
                            if line.place == Place::Earlier {
                                passed_color
                            } else {
                                line_color
                            }
                        });
                        let circle_color = match (marker, line.place) {
                            (Marker::Here, _) => here_color,
                            (_, Place::Earlier) => passed_color,
                            _ => line_color,
                        };
                        trip_line(
                            line,
                            marker,
                            above,
                            below,
                            circle_color,
                            if line.place == Place::Earlier {
                                dimmed
                            } else {
                                text_primary
                            },
                            delay_column,
                        )
                    })
                    .collect();
                // The scrolling area spans the whole drawer, from behind the
                // card to the bottom edge, so lines slide under the card and
                // out at the bottom. The spacers keep them clear of both when
                // the list is scrolled to an end; scrolling by whole lines
                // still lands a line at the card's edge.
                let list = ScrollView::new_controlled(scroll_controller)
                    .width(Size::Fill)
                    .height(Size::px(DRAWER_OVERLAP + content_height + DRAWER_BOTTOM))
                    .child(rect().height(Size::px(DRAWER_OVERLAP)))
                    .children(rows)
                    .child(rect().height(Size::px(DRAWER_BOTTOM)));
                // Both this list and the page scroll by dragging. A touch that
                // starts here must not also start dragging the page, or the two
                // fight over the finger. A list that fits doesn't scroll, so
                // there the page keeps the drag.
                rect()
                    .width(Size::Fill)
                    .on_pointer_down(move |e: Event<PointerEventData>| {
                        if scrolls {
                            e.stop_propagation();
                        }
                    })
                    .child(list)
                    .into_element()
            }
        };

        // Slid up under the card by the part not yet shown, so the drawer
        // appears from beneath it.
        // It starts behind the card (the card is drawn on top), so no gap
        // shows under the card's rounded corners.
        let drawer_height = DRAWER_OVERLAP + content_height + DRAWER_BOTTOM;
        let open = (self.open_percent / 100.0).clamp(0.0, 1.0);
        let shown = DRAWER_OVERLAP + (drawer_height - DRAWER_OVERLAP) * open;
        let corners = (0.0, 0.0, 6.0, 6.0);
        rect()
            .width(Size::Fill)
            .margin((-DRAWER_OVERLAP, 0.0, 0.0, 0.0))
            .height(Size::px(shown))
            .child(shadow_behind(corners))
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::Fill)
                    .corner_radius(corners)
                    .layer(Layer::Relative(DRAWER_LAYER))
                    .background(DRAWER_COLOR)
                    .overflow(Overflow::Clip)
                    .child(
                        rect()
                            .width(Size::Fill)
                            .offset_y(-(drawer_height - shown))
                            .child(content),
                    ),
            )
            .into_element()
    }
}

/// One stop's line: the route line with the stop's circle, the name, the
/// time and the delay.
fn trip_line(
    line: &TripLine,
    marker: Marker,
    above: Option<Color>,
    below: Option<Color>,
    circle_color: Color,
    text_color: Color,
    delay_column: bool,
) -> Element {
    let weight = if line.place == Place::Here {
        FontWeight::BOLD
    } else {
        FontWeight::NORMAL
    };
    let segment = |color: Option<Color>, top: f32| {
        rect()
            .position(
                Position::new_absolute()
                    .top(top)
                    .left((LINE_COLUMN_WIDTH - LINE_WIDTH) / 2.0),
            )
            .width(Size::px(LINE_WIDTH))
            .height(Size::px(LINE_HEIGHT / 2.0))
            .background(color.unwrap_or(Color::TRANSPARENT))
    };
    let diameter = marker.diameter();
    let circle = rect()
        .width(Size::px(diameter))
        .height(Size::px(diameter))
        .corner_radius(diameter / 2.0)
        .background(circle_color);
    let circle = if marker == Marker::Stop {
        circle
    } else {
        // Ends and the user's stop are rings around a light centre, so they
        // read as places rather than dots.
        circle
            .border(
                Border::new()
                    .fill(circle_color)
                    .width(3.0)
                    .alignment(BorderAlignment::Inner),
            )
            .background(DRAWER_COLOR)
    };

    rect()
        .width(Size::Fill)
        .height(Size::px(LINE_HEIGHT))
        .padding((0.0, 12.0, 0.0, 8.0))
        .direction(Direction::Horizontal)
        .cross_align(Alignment::Center)
        .content(Content::Flex)
        .spacing(8.0)
        .child(
            rect()
                .width(Size::px(LINE_COLUMN_WIDTH))
                .height(Size::px(LINE_HEIGHT))
                .center()
                .child(segment(above, 0.0))
                .child(segment(below, LINE_HEIGHT / 2.0))
                .child(circle),
        )
        .child(
            label()
                .width(Size::flex(1.0))
                .color(text_color)
                .font_size(16.0)
                .font_weight(weight)
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .text(line.name.clone()),
        )
        // Before the time, so every time ends at the same right edge whether
        // or not the bus is late.
        .maybe_child(delay_column.then(|| {
            label()
                .width(Size::px(28.0))
                .text_align(TextAlign::End)
                .color(DELAY_COLOR)
                .font_size(14.0)
                .font_weight(FontWeight::BOLD)
                .text(line.delay.clone().unwrap_or_default())
        }))
        .child(
            label()
                .color(text_color)
                .font_size(16.0)
                .font_weight(weight)
                .max_lines(1)
                .text(line.time.clone()),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{self, WEDNESDAY};

    /// The trip leaving Viru (10001-1) at `minute` on Wednesday, seen from
    /// `stop_id` at `at`.
    fn lines(minute: u32, stop_id: &str, at: u32, delay: Option<u32>) -> Vec<TripLine> {
        let conn = test_fixtures::db();
        let trip_id = db::stop_timetable(&conn, "10001-1", WEDNESDAY, 3)
            .unwrap()
            .into_iter()
            .find(|entry| entry.minute == minute)
            .unwrap()
            .trip
            .trip_id;
        let here = db::stop_timetable(&conn, stop_id, WEDNESDAY, 3)
            .unwrap()
            .into_iter()
            .find(|entry| entry.trip.trip_id == trip_id && entry.minute == at)
            .unwrap()
            .trip;
        trip_lines(
            &db::trip_stops(&conn, trip_id).unwrap(),
            here,
            "in 3 min",
            "Ends here",
            delay,
        )
    }

    fn shown(lines: &[TripLine]) -> Vec<(Place, &str, &str, Option<&str>)> {
        lines
            .iter()
            .map(|line| {
                (
                    line.place,
                    line.name.as_str(),
                    line.time.as_str(),
                    line.delay.as_deref(),
                )
            })
            .collect()
    }

    #[test]
    fn earlier_stops_are_greyed_and_later_ones_carry_the_delay() {
        let lines = lines(480, "10002-1", 482, Some(3));
        assert_eq!(
            shown(&lines),
            [
                (Place::Earlier, "Viru", "08:00", None),
                (Place::Here, "Kaubamaja", "in 3 min", None),
                (Place::Later, "Linnahall", "08:07", Some("+3")),
                (Place::Later, "Kadriorg", "08:12", Some("+3")),
            ]
        );
        // Only 4 stops, so the list starts at the top.
        assert_eq!(first_visible(&lines), 0);
    }

    #[test]
    fn a_trip_ending_here_says_so_in_place_of_the_time() {
        let lines = lines(480, "10011-1", 492, None);
        assert_eq!(lines.last().unwrap().place, Place::Here);
        assert_eq!(lines.last().unwrap().time, "Ends here");
        assert!(lines[..3].iter().all(|line| line.place == Place::Earlier));
    }

    #[test]
    fn a_loop_ends_at_the_stop_it_started_from() {
        let start = lines(600, "10001-1", 600, None);
        assert_eq!(start[0].place, Place::Here);
        assert_eq!(start[0].time, "in 3 min");
        assert_eq!(start[3].place, Place::Later);

        let end = lines(600, "10001-1", 615, None);
        assert_eq!(end[0].place, Place::Earlier);
        assert_eq!(end[3].time, "Ends here");
    }

    fn line(place: Place) -> TripLine {
        TripLine {
            name: String::new(),
            place,
            time: String::new(),
            delay: None,
        }
    }

    #[test]
    fn ends_and_the_users_stop_get_bigger_markers() {
        let lines = lines(480, "10002-1", 482, None);
        let markers: Vec<Marker> = (0..lines.len()).map(|i| marker(&lines, i)).collect();
        assert_eq!(
            markers,
            [Marker::End, Marker::Here, Marker::Stop, Marker::End]
        );

        // At the end of the line the user's stop wins over the end.
        let lines = super::tests::lines(480, "10011-1", 492, None);
        assert_eq!(marker(&lines, lines.len() - 1), Marker::Here);
    }

    #[test]
    fn the_list_scrolls_to_the_users_stop_but_not_past_the_end() {
        let trip = |here: usize, len: usize| -> Vec<TripLine> {
            (0..len)
                .map(|i| {
                    line(match i.cmp(&here) {
                        std::cmp::Ordering::Less => Place::Earlier,
                        std::cmp::Ordering::Equal => Place::Here,
                        std::cmp::Ordering::Greater => Place::Later,
                    })
                })
                .collect()
        };
        assert_eq!(first_visible(&trip(0, 12)), 0);
        assert_eq!(first_visible(&trip(4, 12)), 4);
        // Near the end, the last 5 stops are shown.
        assert_eq!(first_visible(&trip(9, 12)), 7);
        assert_eq!(first_visible(&trip(11, 12)), 7);
        assert_eq!(first_visible(&trip(2, 3)), 0);
    }
}
