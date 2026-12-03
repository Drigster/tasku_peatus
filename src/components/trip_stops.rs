//! The trip view: the stops of the trip a departure row describes, opened as
//! an accordion under the row.

use freya::prelude::*;

use crate::{
    components::format_time,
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
/// the row. A trip that ends at the user's stop says so instead.
pub(crate) fn trip_lines(
    stops: &[TripStop],
    here: TripRef,
    here_time: &str,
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
                Place::Here if Some(stop.seq) == last_seq => "Ends here".to_string(),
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
                let loaded = blocking::unblock(move || -> Result<_, LoadError> {
                    let conn = db::open_reader(&db::path())?;
                    Ok(db::trip_stops(&conn, trip.trip_id)?)
                })
                .await;
                if let Err(e) = &loaded {
                    log::error!("Error loading trip {}: {e}", trip.trip_id);
                }
                if let Ok(loaded) = &loaded {
                    let lines = trip_lines(loaded, trip, "", None);
                    let top = first_visible(&lines) as f32 * LINE_HEIGHT;
                    scroll_controller.scroll_to_y(-(top as i32));
                }
                stops.set(Some(loaded.map_err(|e| e.to_string())));
            });
        });

        let (text_primary, dimmed) = {
            let theme = theme.read();
            (theme.colors.text_primary, theme.colors.text_primary.with_a(110))
        };

        let message = |text: &str| {
            rect()
                .width(Size::Fill)
                .height(Size::px(LINE_HEIGHT))
                .padding((0.0, 12.0))
                .main_align(Alignment::Center)
                .child(label().color(dimmed).font_size(15.0).text(text.to_string()))
                .into_element()
        };

        let Some(trip) = self.trip else {
            return message("No timetable for this departure");
        };
        let lines = match &*stops.read() {
            None => return message("Loading…"),
            Some(Err(_)) => return message("Can't load this trip"),
            Some(Ok(loaded)) => trip_lines(loaded, trip, &here_time, delay_minutes),
        };
        if lines.is_empty() {
            return message("No timetable for this departure");
        }

        let height = LINE_HEIGHT * lines.len().min(VISIBLE_STOPS) as f32;
        ScrollView::new_controlled(scroll_controller)
            .width(Size::Fill)
            .height(Size::px(height))
            .children(
                lines
                    .into_iter()
                    .map(|line| {
                        let color = if line.place == Place::Earlier {
                            dimmed
                        } else {
                            text_primary
                        };
                        let weight = if line.place == Place::Here {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        };
                        rect()
                            .width(Size::Fill)
                            .height(Size::px(LINE_HEIGHT))
                            .padding((0.0, 12.0))
                            .direction(Direction::Horizontal)
                            .cross_align(Alignment::Center)
                            .content(Content::Flex)
                            .spacing(8.0)
                            .child(
                                label()
                                    .width(Size::flex(1.0))
                                    .color(color)
                                    .font_size(16.0)
                                    .font_weight(weight)
                                    .max_lines(1)
                                    .text(line.name),
                            )
                            .child(
                                label()
                                    .color(color)
                                    .font_size(16.0)
                                    .font_weight(weight)
                                    .max_lines(1)
                                    .text(line.time),
                            )
                            .child(
                                label()
                                    .width(Size::px(32.0))
                                    .color(DELAY_COLOR)
                                    .font_size(14.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text(line.delay.unwrap_or_default()),
                            )
                            .into_element()
                    })
                    .collect::<Vec<_>>(),
            )
            .into_element()
    }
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
        trip_lines(&db::trip_stops(&conn, trip_id).unwrap(), here, "in 3 min", delay)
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
