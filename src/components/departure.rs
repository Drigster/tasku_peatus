use chrono::{DateTime, Local};
use freya::{
    animation::{AnimNum, Ease, OnCreation, use_animation},
    icons::lucide,
    prelude::*,
    radio::use_radio,
};

use crate::{
    components::{CARD_LAYER, TripStops, shadow_behind},
    launch_config::DataChannel,
    pages::DISRUPTION_COLOR,
    utils::{
        language::tr,
        settings::LiveTimes,
        transit::{db::TripRef, parsers::routes::RouteType},
    },
};

/// Depot runs terminate at the depot instead of serving the line, so they are
/// called out rather than blending into the times list.
const DEPOT_TIME_COLOR: Color = Color::from_rgb(0x9c, 0x16, 0x30);

pub(crate) fn format_time(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// The local clock time at `timestamp`, in epoch seconds.
fn clock_time(timestamp: i64) -> String {
    DateTime::from_timestamp(timestamp, 0)
        .map(|time| time.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

/// How far away a departure is, in the unit the countdown shows it in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Countdown {
    /// Within 30 seconds, with the seconds left.
    Now(u32),
    Seconds(u32),
    Minutes(u32),
    Hours(u32),
}

impl Countdown {
    pub(crate) fn new(seconds: u32) -> Self {
        match seconds {
            0..=30 => Self::Now(seconds),
            31..60 => Self::Seconds(seconds),
            60..3600 => Self::Minutes(seconds / 60),
            _ => Self::Hours(seconds / 3600),
        }
    }

    /// The countdown column's two lines, a large value and a small unit. "now"
    /// is over the remaining seconds.
    fn column(self) -> (String, String) {
        match self {
            Self::Now(count) => (tr!("now"), count.to_string()),
            Self::Seconds(count) => (count.to_string(), tr!("seconds", count: count)),
            Self::Minutes(count) => (count.to_string(), tr!("minutes", count: count)),
            Self::Hours(count) => (count.to_string(), tr!("hours", count: count)),
        }
    }

    /// The same on one line, such as "in 5 minutes".
    fn line(self) -> String {
        match self {
            Self::Now(_) => tr!("now"),
            Self::Seconds(count) => tr!("in-seconds", count: count),
            Self::Minutes(count) => tr!("in-minutes", count: count),
            Self::Hours(count) => tr!("in-hours", count: count),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct ScheduledTime {
    pub(crate) text: String,
    /// True when only the static timetable lists this departure and the live
    /// feed has not confirmed it. Shown underlined.
    pub(crate) schedule_only: bool,
    /// True when this departure runs to the depot (destination key "dp").
    /// Highlighted so it is not mistaken for a normal service.
    pub(crate) to_depot: bool,
}

#[derive(Clone, PartialEq)]
pub struct DepartureTimes {
    pub(crate) destination_name: String,
    /// Seconds until departure as reported by the live feed, or `None` when the
    /// feed says nothing about this route. A countdown is only meaningful in
    /// the first case.
    pub(crate) until: Option<u32>,
    pub(crate) extra_data: Option<String>,
    /// The next few upcoming departures, pre-formatted where the schedule is
    /// filtered so they are not rebuilt on every clock tick.
    pub(crate) scheduled_times: Vec<ScheduledTime>,
    /// First upcoming scheduled departure, minutes from midnight. Used to order
    /// rows deterministically when their live countdowns tie.
    pub(crate) next_scheduled: Option<u32>,
    /// The timetabled trip of the departure the row describes first: the
    /// one the countdown counts down to, or else the first time. `None` when
    /// the timetable doesn't have it.
    pub(crate) trip: Option<TripRef>,
    /// Minutes that departure is late by, from the live feed. Only lateness
    /// is kept; on time and early are `None`.
    pub(crate) delay_minutes: Option<u32>,
}

#[derive(Clone, PartialEq)]
pub struct DepartureComponent {
    pub route_type: RouteType,
    pub departure_times: DepartureTimes,
}

impl DepartureComponent {
    pub fn new(route_type: RouteType, departure_times: DepartureTimes) -> Self {
        Self {
            route_type,
            departure_times,
        }
    }
}

impl Component for DepartureComponent {
    /// Rows are sorted by time-until-departure, which reorders them constantly.
    /// Keying on the route keeps each row's scope attached to its route instead
    /// of to a list position. One row per `RouteType` per stop, so this is
    /// unique among siblings.
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.route_type)
    }

    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let radio = use_radio(DataChannel::TickUpdate);

        // Derived from the shared clock rather than a per-row timer. Reading
        // `departures_fetched_at` needs no subscription of its own: when it
        // changes, so does `until`, and the parent re-renders this row.
        // Only the live feed can support a countdown. Without it the row falls
        // back to showing when the next timetabled departure is due.
        let countdown = self.departure_times.until.map(|until| {
            let data = radio.read();
            let elapsed = (data.now - data.departures_fetched_at).max(0);
            until.saturating_sub(elapsed.min(u32::MAX as i64) as u32)
        });

        // The clock time it leaves at instead, if the user prefers that.
        let live_times = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.live_times);
        let live_clock_time = self
            .departure_times
            .until
            .filter(|_| *live_times.read() == LiveTimes::ClockTime)
            .map(|until| clock_time(radio.read().departures_fetched_at + i64::from(until)));

        let (transport_icon, transport_color) = self.route_type.get_transport_icon_and_color();

        // A current disruption names this route.
        let notices = radio.slice(DataChannel::NoticesUpdate, |s| &s.notices);
        let disrupted = notices.read().as_deref().is_some_and(|notices| {
            notices.iter().any(|notice| {
                notice.is_current_disruption() && notice.routes.contains(&self.route_type)
            })
        });

        // Tapping the row opens the trip of its next departure under it.
        let mut expanded = use_state(|| false);
        // Starts closed. `Finish` would jump it open, mounting every row's
        // drawer at startup, loading its trip, and animating it shut.
        let mut animation = use_animation(|conf| {
            conf.on_creation(OnCreation::Nothing);
            AnimNum::new(0., 100.).ease(Ease::InOut).time(200)
        });
        use_side_effect(move || {
            if expanded() {
                if animation.peek().value() != 100.0 && !*animation.is_running().read() {
                    animation.start();
                }
            } else if animation.peek().value() != 0.0 && !*animation.is_running().read() {
                animation.reverse();
            }
        });
        let open_percent = animation.read().value();

        // For the log of what the user taps.
        let route_label = format!("{:?}", self.route_type);
        let destination = self.departure_times.destination_name.clone();
        let trip_id = self.departure_times.trip.map(|trip| trip.trip_id);

        // The user's stop in the trip view shows what the row shows.
        let here_time = match countdown {
            _ if live_clock_time.is_some() => live_clock_time.clone().unwrap_or_default(),
            Some(seconds) => Countdown::new(seconds).line(),
            None => self
                .departure_times
                .next_scheduled
                .map(format_time)
                .unwrap_or_default(),
        };

        let (primary, text_primary) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Primary),
                theme.color(ColorRole::TextPrimary),
            )
        };

        rect()
            .width(Size::Fill)
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::px(70.0))
                    .child(shadow_behind(6.0))
                    .child(
                        rect()
                            .width(Size::Fill)
                            .height(Size::px(70.0))
                            .corner_radius(6.0)
                            // In front of the trip drawer, which starts behind it,
                            // and of every shadow.
                            .layer(Layer::Relative(CARD_LAYER))
                            .background(primary)
                            .direction(Direction::Horizontal)
                            .content(Content::Flex)
                            .on_press(move |_| {
                                expanded.toggle();
                                log::info!(
                                    "{} the trip of {} to {}{}",
                                    if expanded() { "Opened" } else { "Closed" },
                                    route_label,
                                    destination,
                                    trip_id
                                        .map(|id| format!(" (trip {id})"))
                                        .unwrap_or_default()
                                );
                            })
                            .child(
                                rect()
                                    .height(Size::px(70.0))
                                    .width(Size::px(70.0))
                                    .padding(10.0)
                                    .center()
                                    .child(
                                        SvgViewer::new(transport_icon)
                                            .width(Size::Fill)
                                            .height(Size::Fill),
                                    ),
                            )
                            .child(
                                rect()
                                    .width(Size::flex(1.0))
                                    .height(Size::Fill)
                                    .spacing(4.0)
                                    .overflow(Overflow::Clip)
                                    .main_align(Alignment::Center)
                                    .child(
                                        rect()
                                            .spacing(4.0)
                                            .direction(Direction::Horizontal)
                                            .cross_align(Alignment::Center)
                                            .child(route_badge(&self.route_type, text_primary))
                                            .child(
                                                label()
                                                    .font_size(20.0)
                                                    .font_weight(FontWeight::BOLD)
                                                    .max_lines(1)
                                                    .text(
                                                        self.departure_times
                                                            .destination_name
                                                            .clone(),
                                                    ),
                                            )
                                            // After the destination, where it
                                            // reads as part of the route.
                                            .maybe_child(disrupted.then(|| {
                                                SvgViewer::new(lucide::triangle_alert())
                                                    .color(DISRUPTION_COLOR)
                                                    .stroke_width(2.5)
                                                    .width(Size::px(20.0))
                                                    .height(Size::px(20.0))
                                                    .into_element()
                                            })),
                                    )
                                    .child({
                                        // One span per time so the unconfirmed ones can
                                        // be underlined individually; the separators stay
                                        // undecorated so the rule does not run through
                                        // the commas. Spans inherit the paragraph's
                                        // colour and size and only override decoration.
                                        let mut spans: Vec<Span<'static>> = Vec::new();
                                        for scheduled in &self.departure_times.scheduled_times {
                                            if !spans.is_empty() {
                                                spans.push(Span::new(", "));
                                            }

                                            // The two markers are independent: a depot
                                            // run can also be unconfirmed.
                                            let mut span = Span::new(scheduled.text.clone());
                                            if scheduled.to_depot {
                                                span = span
                                                    .color(DEPOT_TIME_COLOR)
                                                    .font_weight(FontWeight::BOLD);
                                            }
                                            if scheduled.schedule_only {
                                                span =
                                                    span.text_decoration(TextDecoration::Underline);
                                            }
                                            spans.push(span);
                                        }

                                        paragraph()
                                            .color(text_primary)
                                            .font_size(15.0)
                                            .max_lines(1)
                                            .spans_iter(spans.into_iter())
                                    }),
                            )
                            .child({
                                rect()
                                    .height(Size::px(70.0))
                                    .width(Size::px(70.0))
                                    .center()
                                    .children({
                                        match countdown {
                                            // Bold, like the countdown: only
                                            // live times are.
                                            _ if live_clock_time.is_some() => vec![
                                                label()
                                                    .color(text_primary)
                                                    .font_size(20.0)
                                                    .font_weight(FontWeight::BOLD)
                                                    .max_lines(1)
                                                    .text(live_clock_time.unwrap_or_default())
                                                    .into_element(),
                                            ],
                                            Some(departure_time) => {
                                                let (value, unit) =
                                                    Countdown::new(departure_time).column();
                                                // "now" is a longer word in some languages.
                                                let size = if value.chars().count() > 4 {
                                                    17.0
                                                } else {
                                                    25.0
                                                };

                                                vec![
                                                    label()
                                                        .color(text_primary)
                                                        .font_size(size)
                                                        .max_lines(1)
                                                        .font_weight(FontWeight::BOLD)
                                                        .text(value)
                                                        .into_element(),
                                                    label()
                                                        .color(text_primary)
                                                        .font_size(14.0)
                                                        .text(unit)
                                                        .into_element(),
                                                ]
                                            }
                                            // A clock time is five characters wide,
                                            // where a countdown is one or two, so it
                                            // needs a smaller size to fit the fixed
                                            // 70px column without wrapping.
                                            None => vec![
                                                label()
                                                    .color(text_primary)
                                                    .font_size(20.0)
                                                    .max_lines(1)
                                                    .text(
                                                        self.departure_times
                                                            .next_scheduled
                                                            .map(format_time)
                                                            .unwrap_or_default(),
                                                    )
                                                    .into_element(),
                                            ],
                                        }
                                    })
                            }),
                    ),
            )
            // Kept while it closes, then dropped, so a closed row doesn't
            // hold its trip.
            .maybe_child((expanded() || open_percent > 0.0).then_some(TripStops {
                trip: self.departure_times.trip,
                line_color: transport_color,
                open_percent,
                here_time,
                delay_minutes: self.departure_times.delay_minutes,
            }))
    }
}

/// A route's number on its transport colour, as the rows and search results
/// show it.
pub fn route_badge(route_type: &RouteType, text_color: Color) -> Element {
    let (_, transport_color) = route_type.get_transport_icon_and_color();
    rect()
        .width(Size::px(35.0))
        .height(Size::px(20.0))
        .center()
        .background(transport_color)
        .corner_radius(8.0)
        .child(
            label()
                .color(text_color)
                .font_size(13.0)
                .font_weight(FontWeight::BLACK)
                .text(route_type.get_route().to_string()),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::{Countdown, format_time};

    #[test]
    fn times_format_as_clock_time_and_wrap_after_midnight() {
        assert_eq!(format_time(0), "00:00");
        assert_eq!(format_time(754), "12:34");
        assert_eq!(format_time(1439), "23:59");
        assert_eq!(format_time(1444), "00:04");
    }

    #[test]
    fn countdown_picks_a_unit() {
        for (seconds, countdown) in [
            (0, Countdown::Now(0)),
            (30, Countdown::Now(30)),
            (31, Countdown::Seconds(31)),
            (59, Countdown::Seconds(59)),
            (60, Countdown::Minutes(1)),
            (3599, Countdown::Minutes(59)),
            (3600, Countdown::Hours(1)),
            (7300, Countdown::Hours(2)),
        ] {
            assert_eq!(Countdown::new(seconds), countdown);
        }
    }
}
