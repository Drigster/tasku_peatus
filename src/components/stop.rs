use chrono::{Datelike, Local, Timelike};
use freya::{
    animation::{AnimNum, Ease, OnCreation, use_animation},
    icons::lucide,
    prelude::*,
    radio::use_radio,
};

use std::collections::{HashMap, HashSet};

use crate::{
    components::{
        CARD_LAYER, DepartureComponent, DepartureTimes, ScheduledTime, format_time, shadow_behind,
    },
    launch_config::DataChannel,
    utils::language::tr,
    utils::transit::{
        db::{MINUTES_PER_DAY, NIGHT_ENDS_MINUTES, TimetableEntry, TripRef},
        parsers::{departures::Departure, routes::RouteType, stops::StopRadius},
    },
};

/// Days between chrono's "days from CE" epoch and the epoch the transit feed
/// uses for its `valid_from` / `valid_to` day numbers.
const FEED_DAY_EPOCH_OFFSET: i32 = 719_163;

/// The star of a favourite stop.
const FAVOURITE_COLOR: Color = Color::from_rgb(0xe8, 0xa3, 0x00);

/// The stop's name, with its distance when the user's location is known.
fn heading(stop: &StopRadius) -> String {
    match stop.distance {
        Some(distance) => format!("{} - {distance}m", stop.name),
        None => stop.name.clone(),
    }
}

/// Colour of the ids under or beside a stop's name.
pub(crate) const STOP_ID_COLOR: Color = Color::from_rgb(110, 110, 110);

/// Both ids of a stop, as developer mode shows them.
pub(crate) fn stop_ids(stop_id: &str, siri_id: &str) -> String {
    format!("{stop_id} · SIRI {siri_id}")
}

/// How many upcoming scheduled departures a row shows.
const DISPLAYED_SCHEDULED_TIMES: usize = 5;

/// One upcoming departure taken from the static timetable, before the live feed
/// is merged in.
struct Upcoming<'a> {
    minutes: u32,
    destination_name: &'a str,
    to_depot: bool,
    /// `None` for a departure only the live feed knows.
    trip: Option<TripRef>,
}

#[derive(Clone, PartialEq)]
pub struct StopComponent {
    pub stop: StopRadius,
    nearby: bool,
}

impl StopComponent {
    pub fn new(stop: StopRadius) -> Self {
        Self {
            stop,
            nearby: false,
        }
    }

    /// Leaves out the kinds of transport hidden on the Nearby page.
    pub fn nearby(mut self) -> Self {
        self.nearby = true;
        self
    }
}

impl Component for StopComponent {
    /// The list is re-sorted by distance on every location update. Keying on the
    /// stop id keeps each scope — and its expanded/collapsed state — attached to
    /// its stop instead of to a list position.
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.stop.stop_id)
    }

    fn render(&self) -> impl IntoElement {
        // Every hook runs before any early return. Freya hooks are positional
        // per scope and panic if the sequence differs between runs, so a render
        // that bailed out early used to be a latent crash.
        let theme = use_theme();
        let radio = use_radio(DataChannel::SettingsUpdate);
        let ids = radio
            .read()
            .settings
            .shows_stop_ids()
            .then(|| stop_ids(&self.stop.stop_id, &self.stop.siri_id));
        let header_height = if ids.is_some() { 48.0 } else { 35.0 };
        let mut open = use_state(|| true);
        let mut animation = use_animation(|conf| {
            conf.on_creation(OnCreation::Finish);
            (
                AnimNum::new(0., 100.).ease(Ease::InOut).time(200),
                AnimNum::new(0., 90.).ease(Ease::InOut).time(200),
            )
        });

        use_side_effect({
            move || {
                if open() {
                    if animation.peek().0.value() != 100.0 && !*animation.is_running().read() {
                        animation.start();
                    }
                } else if animation.peek().0.value() != 0.0 && !*animation.is_running().read() {
                    animation.reverse();
                }
            }
        });

        let height = animation.read().0.value();
        let rotation = animation.read().1.value();

        let (primary, text_primary) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Primary),
                theme.color(ColorRole::TextPrimary),
            )
        };

        let stop_name = self.stop.name.clone();
        let stop_id = self.stop.stop_id.clone();

        rect()
            .width(Size::Fill)
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::px(header_height))
                    .margin((0.0, 4.0, 4.0, 4.0))
                    .child(shadow_behind(6.0))
                    .child(
                        rect()
                            .width(Size::Fill)
                            .height(Size::Fill)
                            .spacing(2.0)
                            .corner_radius(6.0)
                            .layer(Layer::Relative(CARD_LAYER))
                            .background(primary)
                            .direction(Direction::Horizontal)
                            .content(Content::Flex)
                            .child(
                                rect()
                                    .direction(Direction::Horizontal)
                                    .on_press(move |_| {
                                        open.set(!open());
                                        log::info!(
                                            "{} stop {} ({})",
                                            if open() { "Opened" } else { "Closed" },
                                            stop_name,
                                            stop_id
                                        );
                                    })
                                    .child(
                                        rect()
                                            .width(Size::px(35.0))
                                            .height(Size::px(35.0))
                                            .padding(2.0)
                                            .center()
                                            .child(
                                                SvgViewer::new(lucide::chevron_right())
                                                    .rotation(rotation)
                                                    .width(Size::Fill)
                                                    .height(Size::Fill),
                                            ),
                                    )
                                    .child(
                                        rect()
                                            .height(Size::Fill)
                                            .main_align(Alignment::Center)
                                            .overflow(Overflow::Clip)
                                            .child(
                                                label()
                                                    .color(text_primary)
                                                    .font_size(20.0)
                                                    .max_lines(1)
                                                    .text(heading(&self.stop)),
                                            )
                                            .maybe_child(ids.map(|ids| {
                                                label()
                                                    .color(STOP_ID_COLOR)
                                                    .font_size(12.0)
                                                    .max_lines(1)
                                                    .text(ids)
                                            })),
                                    ),
                            )
                            .child(rect().width(Size::flex(1.0)))
                            .child(FavouriteStar::new(&self.stop)),
                    ),
            )
            .child(
                rect()
                    .padding((4.0, 0.0, 0.0, 0.0))
                    .width(Size::Fill)
                    .visible_height(VisibleSize::inner_percent(height))
                    .spacing(4.0)
                    .padding((0.0, 4.0, 4.0, 4.0))
                    .overflow(Overflow::Clip)
                    .child(StopDepartures::new(&self.stop).nearby(self.nearby)),
            )
    }
}

/// A stop's departure rows, or a "No departures" card: the body of a stop
/// card and of an opened search result.
#[derive(Clone, PartialEq)]
pub struct StopDepartures {
    stop_id: String,
    siri_id: String,
    nearby: bool,
}

impl StopDepartures {
    pub fn new(stop: &StopRadius) -> Self {
        Self {
            stop_id: stop.stop_id.clone(),
            siri_id: stop.siri_id.clone(),
            nearby: false,
        }
    }

    /// Whether to leave out the kinds of transport hidden on the Nearby page.
    pub fn nearby(mut self, nearby: bool) -> Self {
        self.nearby = nearby;
        self
    }
}

impl Component for StopDepartures {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let radio = use_radio(DataChannel::TimetablesUpdate);
        let departures_slice = radio.slice(DataChannel::DeparturesUpdate, |s| {
            &s.transit_data.departures
        });
        let depot_destinations = radio.slice(DataChannel::StopsUpdate, |s| {
            &s.transit_data.depot_destinations
        });
        let filter = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.nearby);
        let primary = theme.read().color(ColorRole::Primary);

        // A stop whose timetable is still loading shows its live rows alone.
        // So does one whose timetable is for the day before: just after
        // midnight, until the new day's lookup is applied, its minutes would
        // be read against the new day's clock.
        let clock = ServiceClock::now();
        let data = radio.read();
        let timetables = &data.transit_data.timetables;
        let timetable = timetables
            .stops
            .get(&self.stop_id)
            .filter(|_| timetables.day == clock.today)
            .map(Vec::as_slice)
            .unwrap_or_default();

        let departures = departures_slice.read();
        let mut rows = build_rows(
            timetable,
            departures.get(&self.siri_id),
            &depot_destinations.read(),
            clock,
        );
        if self.nearby {
            let shown = filter.read().transport;
            rows.retain(|(route_type, _)| shown.shows(route_type));
        }
        log_first_rows(&rows);

        rect()
            .width(Size::Fill)
            .spacing(4.0)
            .children(if !rows.is_empty() {
                // `rows` is owned and dropped right after, so move the route
                // type and times into each child rather than cloning both per
                // row per render.
                rows.into_iter()
                    .map(|(route_type, departure_times)| {
                        DepartureComponent::new(route_type, departure_times).into_element()
                    })
                    .collect()
            } else {
                vec![
                    rect()
                        .width(Size::Fill)
                        .height(Size::px(70.0))
                        .child(shadow_behind(6.0))
                        .child(
                            rect()
                                .width(Size::Fill)
                                .height(Size::Fill)
                                .corner_radius(6.0)
                                .layer(Layer::Relative(CARD_LAYER))
                                .background(primary)
                                .center()
                                .child(label().text(tr!("no-departures"))),
                        )
                        .into_element(),
                ]
            })
    }
}

/// The star that adds a stop to the favourites or removes it, filled for a
/// favourite.
#[derive(Clone, PartialEq)]
pub struct FavouriteStar {
    stop_id: String,
    name: String,
}

impl FavouriteStar {
    pub fn new(stop: &StopRadius) -> Self {
        Self {
            stop_id: stop.stop_id.clone(),
            name: stop.name.clone(),
        }
    }
}

impl Component for FavouriteStar {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::FavouritesUpdate);
        let mut favourites = radio.slice_mut(DataChannel::FavouritesUpdate, |s| &mut s.favourites);
        let is_favourite = favourites.read().contains(&self.stop_id);
        let stop_id = self.stop_id.clone();
        let name = self.name.clone();

        rect()
            .width(Size::px(35.0))
            .height(Size::px(35.0))
            .padding(4.0)
            .center()
            .on_press(move |_| {
                let updated = crate::utils::favourites::toggled(&favourites.peek(), &stop_id);
                log::info!(
                    "{} favourite {name} ({stop_id})",
                    if updated.contains(&stop_id) {
                        "Added"
                    } else {
                        "Removed"
                    }
                );
                favourites.set(updated.clone());
                blocking::unblock(move || {
                    if let Err(e) = crate::utils::favourites::save(&updated) {
                        log::error!("Could not save the favourites: {e}");
                    }
                })
                .detach();
            })
            .child(
                SvgViewer::new(lucide::star())
                    .maybe(is_favourite, |star| {
                        star.fill(FAVOURITE_COLOR).stroke(FAVOURITE_COLOR)
                    })
                    .width(Size::Fill)
                    .height(Size::Fill),
            )
    }
}

/// Logs, once per run, how long after start the first departure rows showed.
fn log_first_rows(rows: &[(RouteType, DepartureTimes)]) {
    static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !rows.is_empty() && !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        log::info!(
            "Startup: first departure rows after {} ms",
            crate::launch_config::ms_since_start()
        );
    }
}

/// The service day and time the timetable is read against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ServiceClock {
    /// Minutes since local midnight.
    pub(crate) now_minutes: u32,
    /// 1 = Monday … 7 = Sunday.
    pub(crate) weekday: u8,
    /// Feed day number, the domain of `valid_from` / `valid_to`.
    pub(crate) today: u32,
}

impl ServiceClock {
    pub(crate) fn now() -> Self {
        // Resolve the clock once. This used to be `Local::now()` three times per
        // timetable entry — hundreds to thousands of local-timezone lookups per
        // render — plus two `NaiveDate` constructions per entry to compare
        // validity windows. The feed already stores those windows as day
        // numbers, so converting today into the same integer domain lets the
        // comparison be plain integer arithmetic.
        let now = Local::now();
        Self {
            now_minutes: now.num_seconds_from_midnight() / 60,
            weekday: now.weekday().num_days_from_monday() as u8 + 1,
            today: (now.num_days_from_ce() - FEED_DAY_EPOCH_OFFSET) as u32,
        }
    }
}

/// How long before it leaves a depot run of a line that only passes the stop
/// on its way to the depot is listed.
const DEPOT_RUN_LEAD_MINUTES: u32 = 60;

/// Builds a stop's departure rows: one per route, merging the timetable with
/// the live feed, ordered by how soon each departs. `timetable` is the stop's
/// timetable for the service day in `clock`, ordered by minute, as
/// [`crate::utils::transit::db::service_timetable`] gives it: in the small
/// hours it also holds the night before's runs after midnight, moved back a
/// day so they count from the same midnight as `clock`.
pub(crate) fn build_rows(
    timetable: &[TimetableEntry],
    stop_departures: Option<&HashMap<RouteType, Vec<Departure>>>,
    depot_destinations: &HashSet<String>,
    clock: ServiceClock,
) -> Vec<(RouteType, DepartureTimes)> {
    let now_minutes = clock.now_minutes;

    // A late departure has not left yet, but its timetabled minute is already
    // in the past. Dropping it would leave the countdown — which is still
    // ticking down to that very departure — with no scheduled time beside it,
    // so a route's earliest pending entry in the feed lowers its cutoff when
    // it has fallen behind.
    let cutoff = |route_type: &RouteType| {
        let earliest_live = stop_departures
            .and_then(|live| live.get(route_type))
            .and_then(|departures| {
                departures
                    .iter()
                    .map(|departure| u32::from(departure.scheduled_time))
                    .min()
            });
        match earliest_live {
            Some(earliest) if earliest <= now_minutes => earliest.saturating_sub(1),
            _ => now_minutes,
        }
    };

    // No route's cutoff is later than now or earlier than the earliest live
    // departure, so skip everything before that in O(log n).
    let earliest_cutoff = stop_departures
        .into_iter()
        .flat_map(|live| live.keys())
        .map(cutoff)
        .fold(now_minutes, u32::min);
    let start = timetable.partition_point(|entry| entry.minute <= earliest_cutoff);

    // One row per route: every variant of a line is merged, so the same line
    // can contribute times with several destinations.
    // Each route's cutoff, whether it only runs to the depot here (worked
    // out when first needed), and its times so far.
    let mut grouped: Vec<(RouteType, u32, Option<bool>, Vec<Upcoming>)> = Vec::new();

    for entry in &timetable[start..] {
        let index = match grouped
            .iter()
            .position(|(known, _, _, _)| known == &entry.route_type)
        {
            Some(index) => index,
            None => {
                grouped.push((
                    entry.route_type.clone(),
                    cutoff(&entry.route_type),
                    None,
                    Vec::new(),
                ));
                grouped.len() - 1
            }
        };
        let (route_type, route_cutoff, depot_only, upcoming) = &mut grouped[index];

        // The timetable is ordered by minute, so the first few kept are the
        // earliest.
        if entry.minute <= *route_cutoff || upcoming.len() >= DISPLAYED_SCHEDULED_TIMES {
            continue;
        }
        // In the small hours, today's own runs after midnight are almost a
        // day away, but their clock time reads as soon, the same as the night
        // before's runs at that time: "00:30, 00:30". They show again later
        // in the day.
        if now_minutes < NIGHT_ENDS_MINUTES && entry.minute >= MINUTES_PER_DAY {
            continue;
        }
        // Some lines pass a stop only on their evening runs to the depot.
        // Their runs are listed from shortly before, rather than giving them
        // a row all day. A line that also runs normally here keeps its
        // depot runs among its times.
        if entry.to_depot && entry.minute > now_minutes + DEPOT_RUN_LEAD_MINUTES {
            let depot_only = *depot_only.get_or_insert_with(|| {
                !timetable
                    .iter()
                    .any(|other| !other.to_depot && &other.route_type == route_type)
            });
            if depot_only {
                continue;
            }
        }
        // Past minutes survive only while the feed still lists them, so a
        // merely-missed departure stays out.
        let listed_live = stop_departures
            .and_then(|live| live.get(route_type))
            .is_some_and(|departures| {
                departures
                    .iter()
                    .any(|departure| u32::from(departure.scheduled_time) == entry.minute)
            });
        if entry.minute <= now_minutes && !listed_live {
            continue;
        }

        upcoming.push(Upcoming {
            minutes: entry.minute,
            destination_name: entry.destination_name.as_str(),
            to_depot: entry.to_depot,
            trip: Some(entry.trip),
        });
    }

    let grouped = grouped
        .into_iter()
        .map(|(route_type, _, _, upcoming)| (route_type, upcoming));

    let mut rows: Vec<(RouteType, DepartureTimes)> = Vec::new();

    for (route_type, mut upcoming) in grouped {
        let live = stop_departures.and_then(|live| live.get(&route_type));

        // Whatever the feed returns is still to come, so it has to appear
        // even when its scheduled minute has already passed and even when
        // the timetable has no entry for it (an extra run, or one filtered
        // out by weekday or validity). The timetable pass above already
        // covered the entries it does know about, which is where the
        // destination and depot flag come from; anything left is added here
        // from the feed itself.
        if let Some(departures) = live {
            for departure in departures {
                let minutes = u32::from(departure.scheduled_time);
                if upcoming.iter().any(|known| known.minutes == minutes) {
                    continue;
                }

                upcoming.push(Upcoming {
                    minutes,
                    destination_name: departure.destination_name.as_str(),
                    to_depot: depot_destinations.contains(&departure.destination_name),
                    trip: None,
                });
            }
        }

        // Each variant contributed its own earliest few, and more than one
        // weekday bucket can match, so order the merged list before cutting
        // it down. Taking the earliest overall is still correct because the
        // global earliest must come from some variant's earliest.
        upcoming.sort_by_key(|upcoming| upcoming.minutes);
        upcoming.truncate(DISPLAYED_SCHEDULED_TIMES);

        // The destination shown is the one the *next* departure is headed
        // to, so it follows the merged timeline rather than being fixed to
        // whichever variant happened to come first in the data.
        let next = upcoming.first();

        // A departure the live feed reports is confirmed; one it does not
        // mention is schedule-only and gets underlined.
        let scheduled_times: Vec<ScheduledTime> = upcoming
            .iter()
            .map(|upcoming| ScheduledTime {
                text: format_time(upcoming.minutes),
                schedule_only: !live.is_some_and(|departures| {
                    departures
                        .iter()
                        .any(|departure| u32::from(departure.scheduled_time) == upcoming.minutes)
                }),
                to_depot: upcoming.to_depot,
            })
            .collect();

        let destination_name = next
            .map(|next| next.destination_name.to_string())
            .unwrap_or_default();
        let next_scheduled = next.map(|next| next.minutes);
        let trip = next.and_then(|next| next.trip);

        rows.push((
            route_type,
            DepartureTimes {
                destination_name,
                until: None,
                extra_data: None,
                next_scheduled,
                scheduled_times,
                trip,
                delay_minutes: None,
            },
        ));
    }

    if let Some(stop_departures) = stop_departures {
        for (route_type, live_departures) in stop_departures {
            // The soonest arrival, not the first line: a late bus overtaken by
            // the next one leaves the scheduled order and the expected order
            // apart, and the countdown should not depend on the feed's sorting.
            let first = match live_departures
                .iter()
                .min_by_key(|departure| departure.until)
            {
                Some(first) => first,
                None => continue,
            };

            if let Some((_, row)) = rows.iter_mut().find(|(known, _)| known == route_type) {
                // Live data describes the next departure, so it also decides
                // which destination the row shows.
                row.destination_name = first.destination_name.clone();
                row.until = Some(first.until);
                row.extra_data = first.extra_data.clone();
                // The trip follows the countdown too, so tapping the row opens
                // the departure it counts down to.
                row.trip = timetabled_trip(timetable, route_type, first);
                row.delay_minutes = delay_minutes(first);
            } else {
                // Same rule: everything the feed returns is kept, whether
                // or not its scheduled minute has already passed. This route
                // has no timetable entry at this stop, so the depot flag can
                // only come from the destination name the feed reports.
                let mut live_times: Vec<(u32, bool)> = live_departures
                    .iter()
                    .map(|departure| {
                        (
                            u32::from(departure.scheduled_time),
                            depot_destinations.contains(&departure.destination_name),
                        )
                    })
                    .collect();
                live_times.sort_unstable();
                live_times.dedup_by_key(|(minutes, _)| *minutes);
                live_times.truncate(DISPLAYED_SCHEDULED_TIMES);

                rows.push((
                    route_type.clone(),
                    DepartureTimes {
                        destination_name: first.destination_name.clone(),
                        until: Some(first.until),
                        extra_data: first.extra_data.clone(),
                        next_scheduled: live_times.first().map(|(minutes, _)| *minutes),
                        scheduled_times: live_times
                            .into_iter()
                            .map(|(minutes, to_depot)| ScheduledTime {
                                text: format_time(minutes),
                                schedule_only: false,
                                to_depot,
                            })
                            .collect(),
                        trip: timetabled_trip(timetable, route_type, first),
                        delay_minutes: delay_minutes(first),
                    },
                ));
            }
        }
    }

    rows.retain(|(_, times)| times.next_scheduled.is_some() || times.until.is_some());

    // Order by how soon each row departs. A live row knows that directly; a
    // schedule-only row derives it from its next timetabled minute, so the
    // two kinds interleave properly instead of every schedule-only row
    // (which used to share `until == 0`) sinking to the top.
    let seconds_away = |times: &DepartureTimes| match times.until {
        Some(until) => until,
        None => times
            .next_scheduled
            .map(|minute| minute.saturating_sub(now_minutes) * 60)
            .unwrap_or(u32::MAX),
    };

    // Ties are broken explicitly: the previous ordering fell back to
    // `HashMap` iteration order, which is reseeded per map and so
    // reshuffled the visible list on every render.
    rows.sort_by(|a, b| {
        seconds_away(&a.1)
            .cmp(&seconds_away(&b.1))
            .then_with(|| a.1.next_scheduled.cmp(&b.1.next_scheduled))
            .then_with(|| a.0.get_route().cmp(b.0.get_route()))
    });

    rows
}

/// The timetabled trip a live departure runs, found by its route and
/// scheduled minute at this stop. `None` for a run the timetable lacks.
fn timetabled_trip(
    timetable: &[TimetableEntry],
    route_type: &RouteType,
    departure: &Departure,
) -> Option<TripRef> {
    let minute = u32::from(departure.scheduled_time);
    let start = timetable.partition_point(|entry| entry.minute < minute);
    timetable[start..]
        .iter()
        .take_while(|entry| entry.minute == minute)
        .find(|entry| &entry.route_type == route_type)
        .map(|entry| entry.trip)
}

/// Whole minutes a live departure is behind its timetable. `None` when it
/// is on time or early: only lateness is shown.
fn delay_minutes(departure: &Departure) -> Option<u32> {
    let late = (departure.expected_time / 60).saturating_sub(u32::from(departure.scheduled_time));
    (late > 0).then_some(late)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        test_fixtures::{
            self, HOLIDAY_GROUP_1, HOLIDAY_GROUPS_1_AND_2, SATURDAY, WEDNESDAY, clock,
        },
        utils::transit::{
            db,
            parsers::departures::{Departures, parse_departures},
        },
    };

    fn bus(number: &str) -> RouteType {
        RouteType::Bus(number.into())
    }
    fn tram(number: &str) -> RouteType {
        RouteType::Tram(number.into())
    }
    fn trol(number: &str) -> RouteType {
        RouteType::Trol(number.into())
    }

    /// Rows for `stop_id` at `clock`, with `live` as the departures feed.
    fn rows_at(
        stop_id: &str,
        live: &Departures,
        clock: ServiceClock,
    ) -> Vec<(RouteType, DepartureTimes)> {
        let conn = test_fixtures::db();
        let siri_id: String = conn
            .query_row(
                "SELECT siri_id FROM stops WHERE id = ?1",
                [stop_id],
                |row| row.get(0),
            )
            .unwrap();
        let timetable = db::service_timetable(
            &conn,
            stop_id,
            clock.today,
            clock.weekday,
            clock.now_minutes,
        )
        .unwrap();
        build_rows(
            &timetable,
            live.get(&siri_id),
            &db::depot_destinations(&conn).unwrap(),
            clock,
        )
    }

    fn order(rows: &[(RouteType, DepartureTimes)]) -> Vec<RouteType> {
        rows.iter()
            .map(|(route_type, _)| route_type.clone())
            .collect()
    }

    fn row<'a>(
        rows: &'a [(RouteType, DepartureTimes)],
        route_type: &RouteType,
    ) -> &'a DepartureTimes {
        &rows
            .iter()
            .find(|(known, _)| known == route_type)
            .unwrap_or_else(|| panic!("no row for {route_type:?}"))
            .1
    }

    fn texts(times: &DepartureTimes) -> Vec<&str> {
        times
            .scheduled_times
            .iter()
            .map(|time| time.text.as_str())
            .collect()
    }

    fn schedule_only(times: &DepartureTimes) -> Vec<bool> {
        times
            .scheduled_times
            .iter()
            .map(|time| time.schedule_only)
            .collect()
    }

    fn to_depot(times: &DepartureTimes) -> Vec<bool> {
        times
            .scheduled_times
            .iter()
            .map(|time| time.to_depot)
            .collect()
    }

    // --- Viru, Wednesday 07:55, with the live feed ----------------------

    #[test]
    fn rows_are_ordered_by_how_soon_they_leave() {
        let rows = rows_at(
            "10001-1",
            &test_fixtures::live_departures(),
            clock(WEDNESDAY, 3, 7, 55),
        );
        // Live countdowns 180 s, 360 s, 900 s, then timetable-only rows by
        // their next minute: 10:00 and 12:00.
        assert_eq!(
            order(&rows),
            [tram("T1"), bus("5"), bus("73"), bus("9"), trol("3")]
        );
    }

    #[test]
    fn a_late_departure_stays_while_the_feed_lists_it() {
        let rows = rows_at(
            "10001-1",
            &test_fixtures::live_departures(),
            clock(WEDNESDAY, 3, 7, 55),
        );
        let tram = row(&rows, &tram("T1"));

        // 07:50 has passed, but the feed still counts down to it. The expired
        // 08:05 trip (valid to day 20005) is not shown.
        assert_eq!(texts(tram), ["07:50", "08:20"]);
        assert_eq!(schedule_only(tram), [false, false]);
        assert_eq!(tram.until, Some(180));
        assert_eq!(tram.next_scheduled, Some(470));
        assert_eq!(tram.destination_name, "Kadriorg");
    }

    /// A live feed for Viru (siri 1001) with the given departure lines.
    fn viru_feed(lines: &str) -> Departures {
        let body = format!(
            "Transport,RouteNum,ExpectedTimeInSeconds,ScheduleTimeInSeconds,0,version20201024\n\
             stop,1001\n{lines}"
        );
        parse_departures(&[(vec!["1001".to_string()], body)])
            .expect("feed parses")
            .0
    }

    // --- Kadriorg just after midnight ----------------------------------

    /// A live feed for Kadriorg (siri 1011) with the given departure lines.
    /// After midnight the real feed counts seconds from the new midnight.
    fn kadriorg_feed(lines: &str) -> Departures {
        let body = format!(
            "Transport,RouteNum,ExpectedTimeInSeconds,ScheduleTimeInSeconds,60,version20201024\n\
             stop,1011\n{lines}"
        );
        parse_departures(&[(vec!["1011".to_string()], body)])
            .expect("feed parses")
            .0
    }

    #[test]
    fn the_night_befores_last_bus_shows_after_midnight() {
        // 00:01 on Wednesday: Tuesday's 23:50 from Viru reaches Kadriorg at
        // 00:04, before Wednesday's first bus at 08:12.
        let rows = rows_at("10011-1", &Departures::new(), clock(WEDNESDAY, 3, 0, 1));
        let bus = row(&rows, &bus("5"));
        assert_eq!(texts(bus)[0], "00:04");
        assert_eq!(bus.next_scheduled, Some(4));
        assert!(bus.trip.is_some());
    }

    #[test]
    fn after_midnight_the_live_feed_matches_the_night_befores_run() {
        // The feed has the 00:04 a minute late, at 240 s scheduled and 300 s
        // expected from the new midnight, the way the real feed sent it.
        let live = kadriorg_feed("bus,5,300,240,Kadriorg,240,\n");
        let rows = rows_at("10011-1", &live, clock(WEDNESDAY, 3, 0, 1));
        let bus = row(&rows, &bus("5"));

        assert_eq!(texts(bus)[0], "00:04");
        assert!(!bus.scheduled_times[0].schedule_only);
        assert_eq!(bus.until, Some(240));
        assert_eq!(bus.delay_minutes, Some(1));
        // The row opens the night before's trip.
        let conn = test_fixtures::db();
        let tuesday = db::stop_timetable(&conn, "10011-1", WEDNESDAY - 1, 2).unwrap();
        let last = tuesday.iter().find(|entry| entry.minute == 1444).unwrap();
        assert_eq!(bus.trip, Some(last.trip));
    }

    #[test]
    fn a_late_bus_and_the_next_one_bunched_together_are_both_confirmed() {
        // 08:12: the 08:00 is 13 min late, and the 08:15 is right behind it.
        let live = viru_feed(
            "bus,5,29580,28800,Kadriorg,60,\n\
             bus,5,29640,29700,Linnahall,120,\n",
        );
        let rows = rows_at("10001-1", &live, clock(WEDNESDAY, 3, 8, 12));
        let bus = row(&rows, &bus("5"));

        assert_eq!(texts(bus), ["08:00", "08:15", "08:30", "15:00", "21:40"]);
        assert_eq!(schedule_only(bus), [false, false, true, true, true]);
        assert_eq!(bus.until, Some(60));
        assert_eq!(bus.next_scheduled, Some(480));
        assert_eq!(bus.destination_name, "Kadriorg");
    }

    #[test]
    fn a_departure_that_left_while_an_earlier_one_is_late_is_dropped() {
        // 08:16: the 08:00 is still on its way, the 08:15 already left on time
        // and is gone from the feed.
        let live = viru_feed("bus,5,29820,28800,Kadriorg,60,\n");
        let rows = rows_at("10001-1", &live, clock(WEDNESDAY, 3, 8, 16));
        let bus = row(&rows, &bus("5"));

        assert_eq!(texts(bus), ["08:00", "08:30", "15:00", "21:40", "23:50"]);
        assert_eq!(schedule_only(bus), [false, true, true, true, true]);
        assert_eq!(bus.until, Some(60));
    }

    #[test]
    fn an_overtaken_late_bus_does_not_set_the_countdown() {
        // 08:12: the 08:00 is 20 min late and the 08:15 overtakes it. The feed
        // lines are in scheduled order on purpose: the countdown must follow
        // the soonest arrival whatever the order.
        let live = viru_feed(
            "bus,5,30000,28800,Kadriorg,480,\n\
             bus,5,29640,29700,Linnahall,120,\n",
        );
        let rows = rows_at("10001-1", &live, clock(WEDNESDAY, 3, 8, 12));
        let bus = row(&rows, &bus("5"));

        assert_eq!(bus.until, Some(120));
        assert_eq!(bus.destination_name, "Linnahall");
        // The times stay in timetable order, both confirmed.
        assert_eq!(&texts(bus)[..2], ["08:00", "08:15"]);
        assert_eq!(&schedule_only(bus)[..2], [false, false]);
    }

    #[test]
    fn a_late_tram_sorts_by_its_countdown_not_its_past_minute() {
        // 08:12: T1's 07:50 is 25 min late, so bus 5 (on time at 08:15) leaves
        // first even though the tram's scheduled minute is earlier.
        let live = viru_feed(
            "bus,5,29700,29700,Linnahall,180,\n\
             tram,T1,30000,28200,Kadriorg,480,\n",
        );
        let rows = rows_at("10001-1", &live, clock(WEDNESDAY, 3, 8, 12));

        assert_eq!(order(&rows)[..2], [bus("5"), tram("T1")]);
        assert_eq!(texts(row(&rows, &tram("T1"))), ["07:50", "08:20"]);
    }

    // --- the trip a row opens -------------------------------------------

    /// Wednesday's stop times at Viru (10001-1) of the trip leaving at `minute`.
    fn viru_trip(minute: u32) -> TripRef {
        db::stop_timetable(&test_fixtures::db(), "10001-1", WEDNESDAY, 3)
            .unwrap()
            .into_iter()
            .find(|entry| entry.minute == minute)
            .unwrap()
            .trip
    }

    #[test]
    fn a_row_opens_the_trip_its_countdown_counts_down_to() {
        // 08:12: the 08:00 is 13 min late and comes first.
        let live = viru_feed(
            "bus,5,29580,28800,Kadriorg,60,\n\
             bus,5,29640,29700,Linnahall,120,\n",
        );
        let rows = rows_at("10001-1", &live, clock(WEDNESDAY, 3, 8, 12));
        let bus = row(&rows, &bus("5"));
        assert_eq!(bus.trip, Some(viru_trip(480)));
        assert_eq!(bus.delay_minutes, Some(13));
    }

    #[test]
    fn an_overtaking_bus_is_the_trip_opened() {
        let live = viru_feed(
            "bus,5,30000,28800,Kadriorg,480,\n\
             bus,5,29640,29700,Linnahall,120,\n",
        );
        let rows = rows_at("10001-1", &live, clock(WEDNESDAY, 3, 8, 12));
        let bus = row(&rows, &bus("5"));
        // The 08:15 short variant, 1 min early: no delay shown.
        assert_eq!(bus.trip, Some(viru_trip(495)));
        assert_eq!(bus.delay_minutes, None);
    }

    #[test]
    fn a_late_tram_past_its_minute_still_opens_its_trip() {
        let rows = rows_at(
            "10001-1",
            &test_fixtures::live_departures(),
            clock(WEDNESDAY, 3, 7, 55),
        );
        let tram = row(&rows, &tram("T1"));
        assert_eq!(tram.trip, Some(viru_trip(470)));
        assert_eq!(tram.delay_minutes, Some(8));
    }

    #[test]
    fn without_live_data_the_first_time_is_the_trip_opened() {
        let rows = rows_at("10001-1", &Departures::new(), clock(WEDNESDAY, 3, 9, 0));
        let bus = row(&rows, &bus("9"));
        assert_eq!(bus.trip, Some(viru_trip(600)));
        assert_eq!(bus.delay_minutes, None);
    }

    #[test]
    fn a_route_only_the_feed_knows_has_no_trip() {
        let rows = rows_at(
            "10001-1",
            &test_fixtures::live_departures(),
            clock(WEDNESDAY, 3, 7, 55),
        );
        assert_eq!(row(&rows, &bus("73")).trip, None);
    }

    #[test]
    fn variants_merge_into_one_row_with_live_extras() {
        let rows = rows_at(
            "10001-1",
            &test_fixtures::live_departures(),
            clock(WEDNESDAY, 3, 7, 55),
        );
        assert_eq!(
            rows.iter().filter(|(known, _)| known == &bus("5")).count(),
            1
        );

        let bus = row(&rows, &bus("5"));
        // 08:00 and 15:00 from the main variant, 08:15 from the short one,
        // 08:45 is an extra run only the feed knows. Cut to five, so 21:40
        // (depot) and 23:50 fall off.
        assert_eq!(texts(bus), ["08:00", "08:15", "08:30", "08:45", "15:00"]);
        assert_eq!(schedule_only(bus), [false, true, true, false, true]);
        assert_eq!(bus.until, Some(360));
        assert_eq!(bus.destination_name, "Kadriorg");
    }

    #[test]
    fn a_route_only_the_feed_knows_gets_its_own_row() {
        let rows = rows_at(
            "10001-1",
            &test_fixtures::live_departures(),
            clock(WEDNESDAY, 3, 7, 55),
        );
        let bus = row(&rows, &bus("73"));

        assert_eq!(texts(bus), ["08:10", "08:40"]);
        assert_eq!(schedule_only(bus), [false, false]);
        // Recognised as a depot run by its destination name alone.
        assert_eq!(to_depot(bus), [true, false]);
        assert_eq!(bus.destination_name, "Pärnu mnt depoo");
        assert_eq!(bus.until, Some(900));
        assert_eq!(bus.extra_data.as_deref(), Some("Z"));
    }

    #[test]
    fn timetable_only_rows_have_no_countdown() {
        let rows = rows_at(
            "10001-1",
            &test_fixtures::live_departures(),
            clock(WEDNESDAY, 3, 7, 55),
        );

        let trol = row(&rows, &trol("3"));
        // Workdays 12:00, Monday–Thursday 12:10, every day 13:20.
        assert_eq!(texts(trol), ["12:00", "12:10", "13:20"]);
        assert_eq!(schedule_only(trol), [true, true, true]);
        assert_eq!(trol.until, None);
        assert_eq!(trol.next_scheduled, Some(720));
        assert_eq!(trol.destination_name, "Hobujaama");

        // Both passes of the loop route through Viru.
        let ring = row(&rows, &bus("9"));
        assert_eq!(texts(ring), ["10:00", "10:15", "11:00", "11:15"]);
    }

    // --- without the live feed ------------------------------------------

    #[test]
    fn destination_follows_the_next_departure() {
        let rows = rows_at("10002-1", &Departures::new(), clock(WEDNESDAY, 3, 7, 55));
        assert_eq!(order(&rows), [bus("5")]);

        let times = row(&rows, &bus("5"));
        assert_eq!(texts(times), ["08:02", "08:17", "08:32", "15:02", "23:52"]);
        assert_eq!(times.destination_name, "Kadriorg");

        let rows = rows_at("10002-1", &Departures::new(), clock(WEDNESDAY, 3, 8, 5));
        assert_eq!(row(&rows, &bus("5")).destination_name, "Linnahall");
    }

    #[test]
    fn a_missed_departure_is_dropped_without_the_feed() {
        let rows = rows_at("10001-1", &Departures::new(), clock(WEDNESDAY, 3, 8, 1));
        assert_eq!(texts(row(&rows, &bus("5")))[0], "08:15");
        assert_eq!(texts(row(&rows, &tram("T1"))), ["08:20"]);
    }

    /// One timetabled run of `route_type` at `minute`.
    fn run(route_type: RouteType, minute: u32, to_depot: bool) -> TimetableEntry {
        TimetableEntry {
            route_type,
            minute,
            destination_name: if to_depot {
                "Pärnu mnt depoo"
            } else {
                "Tondi"
            }
            .into(),
            to_depot,
            trip: TripRef {
                trip_id: i64::from(minute),
                seq: 0,
            },
        }
    }

    fn texts_at(
        timetable: &[TimetableEntry],
        route_type: &RouteType,
        hours: u32,
        minutes: u32,
    ) -> Vec<String> {
        let rows = build_rows(
            timetable,
            None,
            &HashSet::new(),
            clock(WEDNESDAY, 3, hours, minutes),
        );
        rows.iter()
            .find(|(known, _)| known == route_type)
            .map(|(_, times)| texts(times).into_iter().map(String::from).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_line_that_only_runs_to_the_depot_here_shows_from_an_hour_before() {
        // Like T2 at Viru 12102-1: only its evening runs to the depot pass.
        let timetable = [
            run(tram("T2"), 21 * 60 + 41, true),
            run(tram("T2"), 22 * 60 + 4, true),
        ];
        assert!(
            texts_at(&timetable, &tram("T2"), 12, 0).is_empty(),
            "no row yet"
        );
        assert!(texts_at(&timetable, &tram("T2"), 20, 40).is_empty());
        assert_eq!(texts_at(&timetable, &tram("T2"), 20, 41), ["21:41"]);
        assert_eq!(
            texts_at(&timetable, &tram("T2"), 21, 30),
            ["21:41", "22:04"]
        );
    }

    #[test]
    fn a_line_that_also_runs_normally_keeps_its_depot_runs() {
        // Like T4 at Viru 12102-1: normal runs, and late runs to the depot.
        let timetable = [
            run(tram("T4"), 12 * 60 + 30, false),
            run(tram("T4"), 24 * 60 + 36, true),
        ];
        assert_eq!(texts_at(&timetable, &tram("T4"), 12, 0), ["12:30", "00:36"]);
    }

    #[test]
    fn depot_runs_are_marked_from_the_timetable() {
        let rows = rows_at("10001-1", &Departures::new(), clock(SATURDAY, 6, 8, 0));
        let bus = row(&rows, &bus("5"));
        assert_eq!(texts(bus), ["09:00", "21:40", "23:50"]);
        assert_eq!(to_depot(bus), [false, true, false]);
    }

    #[test]
    fn weekend_timetable_and_tie_break_by_route_number() {
        let rows = rows_at("10001-1", &Departures::new(), clock(SATURDAY, 6, 8, 0));
        // Bus 9 and tram T1 both leave at 10:00; ties sort by route number.
        assert_eq!(order(&rows), [bus("5"), bus("9"), tram("T1"), trol("3")]);
        assert_eq!(texts(row(&rows, &tram("T1"))), ["10:00"]);
        assert_eq!(texts(row(&rows, &trol("3"))), ["11:40", "13:20"]);
    }

    #[test]
    fn holiday_runs_another_weekdays_timetable_or_nothing() {
        // Thursday 24 December: group 1 only.
        let rows = rows_at(
            "10001-1",
            &Departures::new(),
            clock(HOLIDAY_GROUP_1, 4, 8, 0),
        );
        assert_eq!(texts(row(&rows, &bus("5"))), ["09:00", "21:40", "23:50"]);
        assert_eq!(
            texts(row(&rows, &tram("T1"))),
            ["10:10"],
            "Sunday timetable"
        );
        assert!(!order(&rows).contains(&trol("3")), "does not run");

        // Friday 25 December: the tram's `*` reference keeps Friday.
        let rows = rows_at(
            "10001-1",
            &Departures::new(),
            clock(HOLIDAY_GROUPS_1_AND_2, 5, 8, 0),
        );
        assert_eq!(texts(row(&rows, &tram("T1"))), ["08:20"]);
        assert_eq!(texts(row(&rows, &bus("5"))), ["09:00", "21:40", "23:50"]);
        assert!(!order(&rows).contains(&trol("3")));
    }

    #[test]
    fn times_past_midnight_show_as_the_next_day() {
        let rows = rows_at("10011-1", &Departures::new(), clock(WEDNESDAY, 3, 23, 55));
        let bus = row(&rows, &bus("5"));
        assert_eq!(texts(bus), ["00:04"]);
        assert_eq!(bus.next_scheduled, Some(1444));
    }

    #[test]
    fn in_the_small_hours_tonights_runs_after_midnight_are_left_out() {
        // A night route with a 00:30 run every night. At 00:01 Tuesday's is
        // 29 minutes away, and Wednesday's (1470) almost a day: it reads as
        // the same 00:30, so it isn't listed.
        let entry = |minute: u32, trip_id: i64| TimetableEntry {
            route_type: bus("N1"),
            minute,
            destination_name: "Kadriorg".into(),
            to_depot: false,
            trip: TripRef { trip_id, seq: 0 },
        };
        let timetable = [entry(30, 1), entry(1470, 2)];
        let rows = build_rows(&timetable, None, &HashSet::new(), clock(WEDNESDAY, 3, 0, 1));
        assert_eq!(texts(row(&rows, &bus("N1"))), ["00:30"]);
    }

    #[test]
    fn a_timetable_loaded_after_midnight_still_shows_tonights_runs() {
        // Timetables are loaded once per service day, so the one looked up
        // at 00:01 is the one the cards use at 23:55.
        let conn = test_fixtures::db();
        let timetable = db::service_timetable(&conn, "10011-1", WEDNESDAY, 3, 1).unwrap();
        let rows = build_rows(
            &timetable,
            None,
            &db::depot_destinations(&conn).unwrap(),
            clock(WEDNESDAY, 3, 23, 55),
        );
        let bus = row(&rows, &bus("5"));
        assert_eq!(texts(bus), ["00:04"]);
        assert_eq!(bus.next_scheduled, Some(1444));
    }

    #[test]
    fn routes_with_nothing_left_today_have_no_row() {
        let rows = rows_at("10004-1", &Departures::new(), clock(WEDNESDAY, 3, 23, 0));
        assert!(rows.is_empty());
    }

    #[test]
    fn a_stop_without_routes_or_live_data_has_no_rows() {
        let rows = rows_at(
            "10003-1",
            &test_fixtures::live_departures(),
            clock(WEDNESDAY, 3, 7, 55),
        );
        assert!(rows.is_empty());
    }
}
