use freya::prelude::{Bytes, Color};
use rusqlite::{Connection, Transaction, params};
use serde::Serialize;
use std::{collections::HashMap, path::PathBuf};

use crate::utils::{
    text_utils::parse_csv_line,
    transit::{
        cache::{self, LoadError},
        db::{self, Feed},
    },
};

static ROUTES_URL: &str = "https://transport.tallinn.ee/data/routes.txt";

#[derive(Debug, Serialize)]
#[allow(dead_code)]
struct RawRoute {
    route_num: String,
    authority: String,
    city: String,
    transport: String,
    operator: String,
    validity_periods: Vec<u64>,
    special_dates: Vec<SpecialDatesRef>,
    route_tag: String,
    route_type: String,
    commercial: String,
    route_name: String,
    weekdays: String,
    streets: String,
    route_stops: Vec<String>,
    route_stops_platforms: String,
    times: Option<ExplodedTimes>,
}

/// One `group,weekday` pair from a route's `SpecialDates` column: on any date
/// in the referenced `SpecialDates` group, the route runs the timetable of
/// `weekday` instead of the calendar one. `Some(0)` means it does not run at
/// all, `None` (`*` in the feed) keeps the calendar weekday.
#[derive(Debug, Clone, Serialize)]
struct SpecialDatesRef {
    group: String,
    weekday: Option<u8>,
}

/// Everything `parse_routes` extracts from `routes.txt`.
struct ParsedRoutes {
    routes: Vec<RawRoute>,
    /// `SpecialDates` groups by id, as feed day numbers.
    special_date_groups: HashMap<String, Vec<u32>>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
struct ExplodedTimes {
    weekdays: Vec<String>,
    valid_from: Vec<i32>,
    valid_to: Vec<i32>,
    low_ground: Vec<bool>,
    times: Vec<Vec<i32>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub enum RouteType {
    Metro(String),
    Bus(String),
    NightBus(String),
    Trol(String),
    Tram(String),
    RegionalBus(String),
    SuburbanBus(String),
    CommercialBus(String),
    IntercityBus(String),
    InternationalBus(String),
    SeasonalBus(String),
    ExpressBus(String),
    MiniBus(String),
    Train(String),
    Plane(String),
    Festival(String),
    EventBus(String),
    Ferry(String),
    Aquabus(String),
    Unknown(String),
}

impl From<(String, String)> for RouteType {
    fn from(s: (String, String)) -> Self {
        match s.0.as_str() {
            "metro" => RouteType::Metro(s.1),
            "bus" => RouteType::Bus(s.1),
            "nightbus" => RouteType::NightBus(s.1),
            "trol" => RouteType::Trol(s.1),
            "tram" => RouteType::Tram(s.1),
            "regionalbus" => RouteType::RegionalBus(s.1),
            "suburbanbus" => RouteType::SuburbanBus(s.1),
            "commercialbus" => RouteType::CommercialBus(s.1),
            "intercitybus" => RouteType::IntercityBus(s.1),
            "internationalbus" => RouteType::InternationalBus(s.1),
            "seasonalbus" => RouteType::SeasonalBus(s.1),
            "expressbus" => RouteType::ExpressBus(s.1),
            "minibus" => RouteType::MiniBus(s.1),
            "train" => RouteType::Train(s.1),
            "plane" => RouteType::Plane(s.1),
            "festival" => RouteType::Festival(s.1),
            "eventbus" => RouteType::EventBus(s.1),
            "ferry" => RouteType::Ferry(s.1),
            "aquabus" => RouteType::Aquabus(s.1),
            _ => RouteType::Unknown(s.1),
        }
    }
}

impl RouteType {
    pub fn get_route(&self) -> &str {
        match self {
            RouteType::Metro(route)
            | RouteType::Bus(route)
            | RouteType::NightBus(route)
            | RouteType::Trol(route)
            | RouteType::Tram(route)
            | RouteType::RegionalBus(route)
            | RouteType::SuburbanBus(route)
            | RouteType::CommercialBus(route)
            | RouteType::IntercityBus(route)
            | RouteType::InternationalBus(route)
            | RouteType::SeasonalBus(route)
            | RouteType::ExpressBus(route)
            | RouteType::MiniBus(route)
            | RouteType::Train(route)
            | RouteType::Plane(route)
            | RouteType::Festival(route)
            | RouteType::EventBus(route)
            | RouteType::Ferry(route)
            | RouteType::Aquabus(route)
            | RouteType::Unknown(route) => route,
        }
    }
    pub fn get_transport_icon_and_color(&self) -> (Bytes, Color) {
        match self {
            // Copied from https://transport.tallinn.ee CSS
            RouteType::Metro(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/subway-variant.svg")),
                Color::from_rgb(0xff, 0x6a, 0x00),
            ),
            RouteType::Bus(..) | RouteType::NightBus(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/bus.svg")),
                Color::from_rgb(0x00, 0xe1, 0xb4),
            ),
            RouteType::Trol(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/bus.svg")),
                Color::from_rgb(0x00, 0x64, 0xd7),
            ),
            RouteType::Tram(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/tram.svg")),
                Color::from_rgb(0xff, 0x60, 0x1e),
            ),
            RouteType::RegionalBus(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/bus.svg")),
                Color::from_rgb(0x9c, 0x16, 0x30),
            ),
            RouteType::SuburbanBus(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/bus.svg")),
                Color::from_rgb(0x00, 0x4a, 0x7f),
            ),
            RouteType::CommercialBus(..)
            | RouteType::IntercityBus(..)
            | RouteType::InternationalBus(..)
            | RouteType::SeasonalBus(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/bus.svg")),
                Color::from_rgb(0x80, 0x00, 0x80),
            ),
            RouteType::ExpressBus(..) | RouteType::MiniBus(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/bus.svg")),
                Color::from_rgb(0x00, 0x80, 0x00),
            ),
            RouteType::Train(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/train.svg")),
                Color::from_rgb(0x00, 0x99, 0x00),
            ),
            RouteType::Plane(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/airplane.svg")),
                Color::from_rgb(0x40, 0x40, 0x40),
            ),
            RouteType::Festival(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/bus.svg")),
                Color::from_rgb(0xff, 0xa5, 0x00),
            ),
            RouteType::EventBus(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/bus.svg")),
                Color::from_rgb(0xff, 0x6a, 0x00),
            ),
            RouteType::Ferry(..) | RouteType::Aquabus(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/ferry.svg")),
                Color::from_rgb(0x00, 0x64, 0xd7),
            ),
            RouteType::Unknown(..) => (
                Bytes::from_static(include_bytes!("../../../assets/MDI/help.svg")),
                Color::from_rgb(0x00, 0x00, 0x00),
            ),
        }
    }
}

/// `destination_key` of a run that ends at the depot instead of serving the
/// line. Derived from the trailing segment of the raw route type, e.g. "b-dp".
pub const DEPOT_DESTINATION_KEY: &str = "dp";

/// Brings the routes in the database at `db_path` up to date with the server.
/// See [`cache::refresh`].
pub async fn refresh_routes(db_path: PathBuf, force: bool) -> Result<cache::Refreshed, LoadError> {
    blocking::unblock(move || {
        cache::refresh(
            Feed::Routes,
            ROUTES_URL,
            "RouteNum;",
            &db_path,
            force,
            import_routes,
        )
    })
    .await
}

/// Parses a `routes.txt` body and replaces the routes in the database with it.
pub(crate) fn import_routes(conn: &mut Connection, body: String) -> Result<(), LoadError> {
    let parsed = parse_routes(body);
    db::replace_feed(conn, Feed::Routes, |tx| insert_routes(tx, &parsed))?;
    Ok(())
}

fn parse_routes(data: String) -> ParsedRoutes {
    let mut lines = data.lines();

    let header: Vec<&str> = lines
        .next()
        .unwrap()
        .trim_start_matches('\u{feff}')
        .split(';')
        .collect();

    let route_num_index = header.iter().position(|x| *x == "RouteNum").unwrap();
    let authority_index = header.iter().position(|x| *x == "Authority").unwrap();
    let city_index = header.iter().position(|x| *x == "City").unwrap();
    let transport_index = header.iter().position(|x| *x == "Transport").unwrap();
    let operator_index = header.iter().position(|x| *x == "Operator").unwrap();
    let validity_periods_index = header.iter().position(|x| *x == "ValidityPeriods").unwrap();
    let special_dates_index = header.iter().position(|x| *x == "SpecialDates").unwrap();
    let route_tag_index = header.iter().position(|x| *x == "RouteTag").unwrap();
    let route_type_index = header.iter().position(|x| *x == "RouteType").unwrap();
    let commercial_index = header.iter().position(|x| *x == "Commercial").unwrap();
    let route_name_index = header.iter().position(|x| *x == "RouteName").unwrap();
    let weekdays_index = header.iter().position(|x| *x == "Weekdays").unwrap();
    let streets_index = header.iter().position(|x| *x == "Streets").unwrap();
    let route_stops_index = header.iter().position(|x| *x == "RouteStops").unwrap();
    let route_stops_platforms_index = header
        .iter()
        .position(|x| *x == "RouteStopsPlatforms")
        .unwrap();

    let header_len = header.len();
    let mut previous_parts = vec![String::new(); header_len];

    let mut routes: Vec<RawRoute> = Vec::new();
    let mut special_date_groups: HashMap<String, Vec<u32>> = HashMap::new();
    for line in lines {
        if line.starts_with("#") {
            continue;
        }

        // Cheap discriminator first: the times rows carry no delimiter at all,
        // and splitting them is the most expensive parse in the file.
        if !line.contains(';') {
            let times = explode_times(line);
            let routes_len = routes.len();
            routes[routes_len - 1].times = Some(times);
            continue;
        }

        let mut parts = parse_csv_line(line, ';');

        if parts.len() < header_len {
            parts.resize(header_len, "".to_string());
        }

        // `SpecialDates` rows open the file and define date groups rather than
        // routes. `Authority` carries over like any other column, so every row
        // until the first real route belongs to the block. Their other columns
        // must not leak into the carry-over, or the first route would inherit
        // a date list as its validity periods.
        if !parts[authority_index].trim().is_empty() {
            previous_parts[authority_index] = parts[authority_index].clone();
        }
        if previous_parts[authority_index] == "SpecialDates" {
            // A row without a group id is meant as a network-wide weekday
            // override, but Tallinn's feed uses it to map every Friday to
            // Sunday onto Monday, which would put weekends on the workday
            // timetable. Holidays come through the route references instead.
            let group = parts[route_num_index].trim();
            if !group.is_empty() {
                special_date_groups.insert(
                    group.to_string(),
                    decode_special_dates(&parts[validity_periods_index]),
                );
            }
            continue;
        }

        for (j, part) in parts.iter_mut().enumerate() {
            if part.trim().is_empty() {
                *part = previous_parts[j].clone();
            } else {
                previous_parts[j] = part.clone();
            }
        }

        let route_num = parts[route_num_index].clone();
        let authority = parts[authority_index].clone();
        let city = parts[city_index].clone();
        let transport = parts[transport_index].clone();
        let operator = parts[operator_index].clone();
        let validity_periods = parts[validity_periods_index]
            .split(",")
            .filter_map(|e| e.parse::<u64>().ok())
            .collect();
        let special_dates = parse_special_dates_refs(&parts[special_dates_index]);
        let route_tag = parts[route_tag_index].clone();
        let route_type = parts[route_type_index].clone();
        let commercial = parts[commercial_index].clone();
        let route_name = parts[route_name_index].clone();
        let weekdays = parts[weekdays_index].clone();
        let streets = parts[streets_index].clone();
        let route_stops = parts[route_stops_index]
            .split(",")
            .map(|e| e.to_string())
            .collect();
        let route_stops_platforms = parts[route_stops_platforms_index].clone();

        let route = RawRoute {
            route_num,
            authority,
            city,
            transport,
            operator,
            validity_periods,
            special_dates,
            route_tag,
            route_type,
            commercial,
            route_name,
            weekdays,
            streets,
            route_stops,
            route_stops_platforms,
            times: None,
        };

        routes.push(route);
    }

    ParsedRoutes {
        routes,
        special_date_groups,
    }
}

/// Decodes a `SpecialDates` row's date list into feed day numbers. Each entry
/// is the gap to the previous day; an empty entry repeats the previous gap, so
/// `20811,1,,6` is days 20811, 20812, 20813 and 20819.
fn decode_special_dates(encoded: &str) -> Vec<u32> {
    let mut day = 0i64;
    let mut gap = 0i64;
    let mut days = Vec::new();

    for token in encoded.split(',') {
        let token = token.trim();
        if !token.is_empty() {
            gap = token.parse().unwrap_or(0);
        }
        day += gap;
        if let Ok(day) = u32::try_from(day) {
            days.push(day);
        }
    }

    days
}

/// Parses a route's `SpecialDates` column, a flat `group,weekday,…` list.
/// `0` alone clears the value carried over from the previous route.
fn parse_special_dates_refs(encoded: &str) -> Vec<SpecialDatesRef> {
    let encoded = encoded.trim();
    if encoded.is_empty() || encoded == "0" {
        return Vec::new();
    }

    let tokens: Vec<&str> = encoded.split(',').map(str::trim).collect();
    tokens
        .chunks(2)
        .filter(|pair| !pair[0].is_empty())
        .map(|pair| SpecialDatesRef {
            group: pair[0].to_string(),
            weekday: pair.get(1).and_then(|weekday| weekday.parse().ok()),
        })
        .collect()
}

/// Resolves a route's `SpecialDates` references into a day → weekday map.
/// The first reference whose group contains a day wins, so a `*` reference
/// still shields that day from later ones.
fn resolve_special_weekdays(
    refs: &[SpecialDatesRef],
    groups: &HashMap<String, Vec<u32>>,
) -> HashMap<u32, u8> {
    let mut resolved: HashMap<u32, Option<u8>> = HashMap::new();

    for special in refs {
        let Some(days) = groups.get(&special.group) else {
            log::trace!("Unknown SpecialDates group: {}", special.group);
            continue;
        };
        for &day in days {
            resolved.entry(day).or_insert(special.weekday);
        }
    }

    resolved
        .into_iter()
        .filter_map(|(day, weekday)| weekday.map(|weekday| (day, weekday)))
        .collect()
}

/// Bit `n` set for each weekday `n` (1 = Monday … 7 = Sunday) in a feed
/// weekday string such as "12345" or "67". Other characters are ignored.
fn weekday_bits(weekdays: &str) -> u8 {
    weekdays
        .chars()
        .filter_map(|day| day.to_digit(10))
        .filter(|day| (1..=7).contains(day))
        .fold(0, |bits, day| bits | 1 << day)
}

/// Inserts every route variant of `parsed` with its stops, special days and
/// trips. A variant is one `routes.txt` row; each column of its times table
/// is one trip, with a time at each stop it serves.
fn insert_routes(tx: &Transaction, parsed: &ParsedRoutes) -> rusqlite::Result<()> {
    let mut insert_variant = tx.prepare(
        "INSERT INTO variants (id, transport, route_num, route_key, route_name,
                               destination_key, destination_name, is_night)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    let mut insert_variant_stop =
        tx.prepare("INSERT INTO variant_stops (variant_id, seq, stop_id) VALUES (?1, ?2, ?3)")?;
    let mut insert_special_day =
        tx.prepare("INSERT INTO special_days (variant_id, day, weekday) VALUES (?1, ?2, ?3)")?;
    let mut insert_trip = tx.prepare(
        "INSERT INTO trips (id, variant_id, weekdays, valid_from, valid_to)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    let mut insert_stop_time =
        tx.prepare("INSERT INTO stop_times (trip_id, seq, minute) VALUES (?1, ?2, ?3)")?;

    let mut trip_id: i64 = 0;
    for (index, route) in parsed.routes.iter().enumerate() {
        let variant_id = index as i64 + 1;
        let destination_key = route
            .route_type
            .rsplit('-')
            .next()
            .unwrap_or(&route.route_type);
        let destination_name = route
            .route_name
            .rsplit(" - ")
            .next()
            .unwrap_or(&route.route_name);
        let is_night = route.route_name.starts_with("ÖÖ");

        insert_variant.execute(params![
            variant_id,
            route.transport,
            route.route_num,
            route.route_type,
            route.route_name,
            destination_key,
            destination_name,
            is_night,
        ])?;
        for (seq, stop_id) in route.route_stops.iter().enumerate() {
            insert_variant_stop.execute(params![variant_id, seq as i64, stop_id])?;
        }
        for (day, weekday) in
            resolve_special_weekdays(&route.special_dates, &parsed.special_date_groups)
        {
            insert_special_day.execute(params![variant_id, day, weekday])?;
        }

        let Some(times) = &route.times else {
            continue;
        };
        for (trip, weekdays) in times.weekdays.iter().enumerate() {
            trip_id += 1;
            insert_trip.execute(params![
                trip_id,
                variant_id,
                weekday_bits(weekdays),
                times.valid_from[trip],
                times.valid_to[trip],
            ])?;
            for seq in 0..route.route_stops.len() {
                let Some(&minute) = times.times.get(seq).and_then(|row| row.get(trip)) else {
                    continue;
                };
                if minute < 0 {
                    continue;
                }
                insert_stop_time.execute(params![trip_id, seq as i64, minute])?;
            }
        }
    }

    Ok(())
}

fn parse_i32_lossy(token: &str, malformed_tokens: &mut Vec<String>) -> i32 {
    match token.trim().parse::<i32>() {
        Ok(value) => value,
        Err(_) => {
            malformed_tokens.push(token.trim().to_string());
            0
        }
    }
}

fn parse_usize_lossy(token: &str, malformed_tokens: &mut Vec<String>) -> usize {
    match token.trim().parse::<usize>() {
        Ok(value) => value,
        Err(_) => {
            malformed_tokens.push(token.trim().to_string());
            0
        }
    }
}

fn decode_rle_i32(
    tokens: &[&str],
    cursor: &mut usize,
    width: usize,
    malformed_tokens: &mut Vec<String>,
) -> Vec<i32> {
    let mut out = Vec::with_capacity(width);

    while *cursor < tokens.len() && out.len() < width {
        let value = parse_i32_lossy(tokens[*cursor], malformed_tokens);
        *cursor += 1;

        if *cursor >= tokens.len() {
            out.push(value);
            break;
        }

        let count_token = tokens[*cursor].trim();
        *cursor += 1;

        let count = if count_token.is_empty() {
            width - out.len()
        } else {
            parse_usize_lossy(count_token, malformed_tokens)
        };

        let count = count.min(width - out.len());
        out.extend(std::iter::repeat_n(value, count));

        if count_token.is_empty() {
            break;
        }
    }

    if out.len() < width {
        out.resize(width, 0);
    }

    out
}

fn decode_rle_string(
    tokens: &[&str],
    cursor: &mut usize,
    width: usize,
    malformed_tokens: &mut Vec<String>,
) -> Vec<String> {
    let mut out = Vec::with_capacity(width);

    while *cursor < tokens.len() && out.len() < width {
        let value = tokens[*cursor].trim().to_owned();
        *cursor += 1;

        if *cursor >= tokens.len() {
            out.push(value);
            break;
        }

        let count_token = tokens[*cursor].trim();
        *cursor += 1;

        let count = if count_token.is_empty() {
            width - out.len()
        } else {
            parse_usize_lossy(count_token, malformed_tokens)
        };

        let count = count.min(width - out.len());
        out.extend(std::iter::repeat_n(value.clone(), count));

        if count_token.is_empty() {
            break;
        }
    }

    if out.len() < width {
        out.resize(width, String::new());
    }

    out
}

fn explode_times(encoded_times: &str) -> ExplodedTimes {
    let tokens: Vec<&str> = encoded_times.split(',').collect();
    if tokens.is_empty() {
        return ExplodedTimes::default();
    }

    let mut malformed_tokens: Vec<String> = Vec::new();

    // Stage 1: decode start times for all trips and low-floor flags.
    let mut cursor = 0usize;
    let mut start_times = Vec::new();
    let mut low_ground = Vec::new();
    let mut previous_time = 0i32;

    while cursor < tokens.len() {
        let token = tokens[cursor].trim();
        if token.is_empty() {
            cursor += 1;
            break;
        }

        let bytes = token.as_bytes();
        let is_low_ground = bytes.first() == Some(&b'+')
            || (bytes.first() == Some(&b'-') && bytes.get(1) == Some(&b'0'));

        previous_time += parse_i32_lossy(token, &mut malformed_tokens);
        start_times.push(previous_time);
        low_ground.push(is_low_ground);
        cursor += 1;
    }

    let width = start_times.len();
    if width == 0 {
        return ExplodedTimes::default();
    }

    // Stage 2-4: decode validity ranges and weekdays using run-length encoded pairs.
    let valid_from = decode_rle_i32(&tokens, &mut cursor, width, &mut malformed_tokens);
    let valid_to = decode_rle_i32(&tokens, &mut cursor, width, &mut malformed_tokens);
    let weekdays = decode_rle_string(&tokens, &mut cursor, width, &mut malformed_tokens);

    // Stage 5: decode row-by-row travel-time deltas to produce absolute minutes for each stop.
    let mut flat_minutes = start_times;
    let mut column_index = width;
    let mut columns_left = width;
    let mut driving_delta = 5i32;

    while cursor + 1 < tokens.len() {
        let delta_token = tokens[cursor].trim();
        cursor += 1;

        if delta_token.is_empty() {
            continue;
        }

        driving_delta += parse_i32_lossy(delta_token, &mut malformed_tokens) - 5;

        let count_token = tokens[cursor].trim();
        cursor += 1;

        let mut count = if count_token.is_empty() {
            columns_left
        } else {
            parse_usize_lossy(count_token, &mut malformed_tokens)
        };

        count = count.min(columns_left);
        columns_left -= count;

        for _ in 0..count {
            let previous_index = column_index.saturating_sub(width);
            if previous_index >= flat_minutes.len() {
                break;
            }

            let next_value = flat_minutes[previous_index] + driving_delta;
            flat_minutes.push(next_value);
            column_index += 1;
        }

        if columns_left == 0 {
            columns_left = width;
            driving_delta = 5;
        }
    }

    // Convert flat minutes into stop rows of raw minute values.
    let mut timetable = Vec::with_capacity(flat_minutes.len().div_ceil(width));

    for row in flat_minutes.chunks(width) {
        let mut stop_times = Vec::with_capacity(row.len());
        for minute in row {
            stop_times.push(*minute);
        }
        timetable.push(stop_times);
    }

    if !malformed_tokens.is_empty() {
        log::warn!(
            "explode_times: malformed token(s): {}",
            malformed_tokens.join(", ")
        );
    }

    ExplodedTimes {
        weekdays,
        valid_from,
        valid_to,
        low_ground,
        times: timetable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    use crate::test_fixtures::{self, ROUTES_REAL_EXCERPT_TXT, ROUTES_TXT};

    /// The id of the variant with this route number and raw route type.
    fn variant_id(conn: &Connection, route_num: &str, route_key: &str) -> i64 {
        conn.query_row(
            "SELECT id FROM variants WHERE route_num = ?1 AND route_key = ?2",
            [route_num, route_key],
            |row| row.get(0),
        )
        .unwrap_or_else(|e| panic!("variant {route_num} {route_key}: {e}"))
    }

    fn special_days(conn: &Connection, variant_id: i64) -> BTreeMap<u32, u8> {
        let mut statement = conn
            .prepare("SELECT day, weekday FROM special_days WHERE variant_id = ?1")
            .unwrap();
        statement
            .query_map([variant_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn raw<'a>(parsed: &'a ParsedRoutes, route_num: &str, route_type: &str) -> &'a RawRoute {
        parsed
            .routes
            .iter()
            .find(|route| route.route_num == route_num && route.route_type == route_type)
            .unwrap_or_else(|| panic!("raw route {route_num} {route_type}"))
    }

    /// Column `trip` of a route's times table: that trip's minute at each stop.
    fn trip_column(route: &RawRoute, trip: usize) -> Vec<i32> {
        let times = route.times.as_ref().expect("route has times");
        times.times.iter().map(|row| row[trip]).collect()
    }

    // --- SpecialDates ---------------------------------------------------

    #[test]
    fn special_dates_are_gaps_and_an_empty_entry_repeats_the_gap() {
        assert_eq!(
            decode_special_dates("20811,1,,6"),
            vec![20811, 20812, 20813, 20819]
        );
        assert_eq!(decode_special_dates("20812"), vec![20812]);
    }

    #[test]
    fn special_date_references_parse_weekday_star_and_clear() {
        let refs = parse_special_dates_refs("2,*,1,7");
        assert_eq!(refs.len(), 2);
        assert_eq!((refs[0].group.as_str(), refs[0].weekday), ("2", None));
        assert_eq!((refs[1].group.as_str(), refs[1].weekday), ("1", Some(7)));

        assert!(parse_special_dates_refs("0").is_empty());
        assert!(parse_special_dates_refs("").is_empty());
    }

    #[test]
    fn first_special_date_reference_wins_and_star_shields_the_day() {
        let groups = HashMap::from([("1".to_string(), vec![10, 11]), ("2".to_string(), vec![11])]);
        let refs = parse_special_dates_refs("2,*,1,7,9,3");
        let resolved = resolve_special_weekdays(&refs, &groups);

        // Day 11 is in group 2 first, whose `*` keeps the calendar weekday.
        assert_eq!(resolved, HashMap::from([(10, 7)]));
    }

    // --- routes.txt parsing --------------------------------------------

    #[test]
    fn special_date_groups_are_read_and_the_network_wide_row_is_ignored() {
        let parsed = parse_routes(ROUTES_TXT.to_string());

        assert_eq!(
            parsed.special_date_groups,
            HashMap::from([
                ("1".to_string(), vec![20811, 20812, 20813, 20820]),
                ("2".to_string(), vec![20812]),
            ])
        );
    }

    #[test]
    fn routes_are_parsed_with_empty_columns_carried_over() {
        let parsed = parse_routes(ROUTES_TXT.to_string());
        assert_eq!(parsed.routes.len(), 7);

        // The SpecialDates block must not leak into the first route.
        let first = raw(&parsed, "5", "a-b");
        assert_eq!(first.authority, "Tallinna TA");
        assert_eq!(first.validity_periods, vec![20000]);
        assert_eq!(first.route_stops.len(), 4);

        // Variant rows leave everything but their own columns empty.
        let back = raw(&parsed, "5", "b-a");
        assert_eq!(back.transport, "bus");
        assert_eq!(back.route_name, "Kadriorg - Viru");
        assert_eq!(back.special_dates.len(), 1);
        assert_eq!(back.route_stops, vec!["10011-1", "10010-1", "10001-2"]);

        let tram = raw(&parsed, "T1", "a-b");
        assert_eq!(tram.transport, "tram");
        assert_eq!(tram.authority, "Tallinna TA");

        // `0` clears the special dates carried over from the route before.
        assert!(raw(&parsed, "9", "a-a").special_dates.is_empty());
    }

    #[test]
    fn times_decode_start_times_validity_weekdays_and_low_floor() {
        let parsed = parse_routes(ROUTES_TXT.to_string());

        let times = raw(&parsed, "5", "a-b").times.clone().unwrap();
        assert_eq!(times.times[0], vec![480, 510, 540, 900, 1430]);
        assert_eq!(times.low_ground, vec![true, true, false, true, true]);
        assert_eq!(times.valid_from, vec![20000; 5]);
        assert_eq!(times.valid_to, vec![0; 5]);
        assert_eq!(
            times.weekdays,
            vec!["12345", "12345", "67", "12345", "1234567"]
        );

        let tram = raw(&parsed, "T1", "a-b").times.clone().unwrap();
        assert_eq!(tram.valid_to, vec![0, 20005, 0, 0, 0]);
        assert_eq!(tram.weekdays, vec!["12345", "12345", "12345", "6", "7"]);
    }

    /// The trip view needs each trip's minute at every stop of its variant,
    /// so the times table has to keep columns intact.
    #[test]
    fn trips_keep_their_times_at_every_stop() {
        let parsed = parse_routes(ROUTES_TXT.to_string());

        let main = raw(&parsed, "5", "a-b");
        assert_eq!(trip_column(main, 0), vec![480, 482, 487, 492]);
        assert_eq!(trip_column(main, 2), vec![540, 542, 547, 554]);
        // Runs past midnight: minutes keep counting instead of wrapping.
        assert_eq!(trip_column(main, 4), vec![1430, 1432, 1437, 1444]);

        let tram = raw(&parsed, "T1", "a-b");
        assert_eq!(trip_column(tram, 0), vec![470, 474]);

        // Loop route: Viru is both the first and the last stop.
        let ring = raw(&parsed, "9", "a-a");
        assert_eq!(ring.route_stops.first(), ring.route_stops.last());
        assert_eq!(trip_column(ring, 1), vec![660, 665, 670, 675]);
    }

    #[test]
    fn real_feed_excerpt_decodes() {
        let parsed = parse_routes(ROUTES_REAL_EXCERPT_TXT.to_string());
        let route = &parsed.routes[0];
        let times = route.times.as_ref().unwrap();

        assert_eq!(route.route_stops.len(), 16);
        assert_eq!(times.times.len(), 16, "one row per stop");
        assert!(times.times.iter().all(|row| row.len() == 3));
        assert_eq!(times.times[0], vec![1414, 1414, 1414]);
        assert_eq!(times.weekdays, vec!["12345", "6", "7"]);
        assert_eq!(times.valid_from, vec![20240; 3]);

        for trip in 0..3 {
            let column = trip_column(route, trip);
            assert!(
                column.windows(2).all(|pair| pair[0] <= pair[1]),
                "trip {trip} goes back in time: {column:?}"
            );
        }
    }

    #[test]
    fn run_length_blocks_fill_the_rest_on_an_empty_count() {
        let mut malformed = Vec::new();

        let tokens = ["5", "2", "7", "", "next"];
        let mut cursor = 0;
        assert_eq!(
            decode_rle_i32(&tokens, &mut cursor, 4, &mut malformed),
            vec![5, 5, 7, 7]
        );
        assert_eq!(tokens[cursor], "next");

        // A short block is padded rather than left short.
        let tokens = ["5", "1"];
        let mut cursor = 0;
        assert_eq!(
            decode_rle_i32(&tokens, &mut cursor, 3, &mut malformed),
            vec![5, 0, 0]
        );

        let tokens = ["12345", "1", "67", ""];
        let mut cursor = 0;
        assert_eq!(
            decode_rle_string(&tokens, &mut cursor, 3, &mut malformed),
            vec!["12345", "67", "67"]
        );
        assert!(malformed.is_empty());
    }

    #[test]
    fn malformed_tokens_count_as_zero() {
        let times = explode_times("10,x,,20000,,0,,1234567,,");
        assert_eq!(times.times[0], vec![10, 10]);
    }

    // --- import into the database -----------------------------------------

    #[test]
    fn each_feed_row_becomes_a_variant_with_its_stops() {
        let conn = test_fixtures::db();

        let mut statement = conn
            .prepare(
                "SELECT v.route_num, v.destination_key FROM variants v
                 JOIN variant_stops vs ON vs.variant_id = v.id
                 WHERE vs.stop_id = '10001-1' ORDER BY 1, 2",
            )
            .unwrap();
        let at_viru: Vec<(String, String)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        // Bus 9 is a loop and lists Viru twice.
        assert_eq!(
            at_viru,
            [
                ("3", "b"),
                ("5", "b"),
                ("5", "b1"),
                ("5", "dp"),
                ("9", "a"),
                ("9", "a"),
                ("T1", "b")
            ]
            .map(|(route, key)| (route.to_string(), key.to_string()))
        );

        let (name, destination, night): (String, String, bool) = conn
            .query_row(
                "SELECT route_name, destination_name, is_night FROM variants WHERE id = ?1",
                [variant_id(&conn, "5", "a-b")],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (name.as_str(), destination.as_str(), night),
            ("Viru - Kadriorg", "Kadriorg", false)
        );

        let depot: String = conn
            .query_row(
                "SELECT destination_name FROM variants WHERE id = ?1",
                [variant_id(&conn, "5", "a-dp")],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(depot, "Pärnu mnt depoo");

        // Every stop a route lists is there, including the last one.
        for stop_id in [
            "10002-1", "10010-1", "10011-1", "10012-1", "10013-1", "10014-1", "10004-1", "10001-2",
        ] {
            let served: bool = conn
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM variant_stops WHERE stop_id = ?1)",
                    [stop_id],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(served, "{stop_id}");
        }
    }

    #[test]
    fn a_trip_keeps_its_time_at_every_stop() {
        let conn = test_fixtures::db();
        let variant = variant_id(&conn, "5", "a-b");

        // The first trip of the main variant, stop by stop: what the trip view
        // will list.
        let mut statement = conn
            .prepare(
                "SELECT vs.stop_id, st.minute FROM stop_times st
                 JOIN trips t ON t.id = st.trip_id
                 JOIN variant_stops vs ON vs.variant_id = t.variant_id AND vs.seq = st.seq
                 WHERE st.trip_id = (SELECT min(id) FROM trips WHERE variant_id = ?1)
                 ORDER BY st.seq",
            )
            .unwrap();
        let trip: Vec<(String, u32)> = statement
            .query_map([variant], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            trip,
            [
                ("10001-1", 480),
                ("10002-1", 482),
                ("10010-1", 487),
                ("10011-1", 492)
            ]
            .map(|(stop, minute)| (stop.to_string(), minute))
        );
    }

    #[test]
    fn trips_keep_their_weekdays_and_validity() {
        let conn = test_fixtures::db();
        let mut statement = conn
            .prepare(
                "SELECT t.weekdays, t.valid_from, t.valid_to FROM trips t
                 JOIN stop_times st ON st.trip_id = t.id AND st.seq = 0
                 WHERE t.variant_id = ?1 ORDER BY st.minute",
            )
            .unwrap();
        let tram: Vec<(u8, u32, u32)> = statement
            .query_map([variant_id(&conn, "T1", "a-b")], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let workdays = weekday_bits("12345");
        assert_eq!(
            tram,
            [
                (workdays, 20000, 0),
                (workdays, 20000, 20005),
                (workdays, 20000, 0),
                (weekday_bits("6"), 20000, 0),
                (weekday_bits("7"), 20000, 0),
            ]
        );
    }

    #[test]
    fn special_dates_resolve_per_variant() {
        let conn = test_fixtures::db();
        let sunday = |days: &[u32]| days.iter().map(|&day| (day, 7)).collect::<BTreeMap<_, _>>();

        assert_eq!(
            special_days(&conn, variant_id(&conn, "5", "a-b")),
            sunday(&[20811, 20812, 20813, 20820])
        );
        // 20812 is in group 2 first, whose `*` keeps the calendar weekday.
        assert_eq!(
            special_days(&conn, variant_id(&conn, "T1", "a-b")),
            sunday(&[20811, 20813, 20820])
        );
        assert_eq!(
            special_days(&conn, variant_id(&conn, "3", "a-b")),
            BTreeMap::from([(20811, 0), (20812, 0), (20813, 0), (20820, 0)])
        );
        assert!(special_days(&conn, variant_id(&conn, "9", "a-a")).is_empty());
    }

    #[test]
    fn weekday_strings_become_bits() {
        assert_eq!(weekday_bits("1234567"), 0b1111_1110);
        assert_eq!(weekday_bits("12345"), 0b0011_1110);
        assert_eq!(weekday_bits("67"), 0b1100_0000);
        assert_eq!(weekday_bits("1234"), 0b0001_1110);
        assert_eq!(weekday_bits(""), 0);
        // Bit 0 stays clear: weekday 0 means "does not run".
        assert_eq!(weekday_bits("0x8"), 0);
    }

    #[test]
    fn importing_again_replaces_the_routes() {
        let mut conn = test_fixtures::db();
        import_routes(&mut conn, ROUTES_TXT.to_string()).unwrap();
        let variants: i64 = conn
            .query_row("SELECT count(*) FROM variants", [], |row| row.get(0))
            .unwrap();
        assert_eq!(variants, 7);
    }

    #[test]
    fn route_types_come_from_the_transport_column() {
        let cases = [
            ("metro", RouteType::Metro("1".into())),
            ("bus", RouteType::Bus("1".into())),
            ("nightbus", RouteType::NightBus("1".into())),
            ("trol", RouteType::Trol("1".into())),
            ("tram", RouteType::Tram("1".into())),
            ("regionalbus", RouteType::RegionalBus("1".into())),
            ("suburbanbus", RouteType::SuburbanBus("1".into())),
            ("commercialbus", RouteType::CommercialBus("1".into())),
            ("intercitybus", RouteType::IntercityBus("1".into())),
            ("internationalbus", RouteType::InternationalBus("1".into())),
            ("seasonalbus", RouteType::SeasonalBus("1".into())),
            ("expressbus", RouteType::ExpressBus("1".into())),
            ("minibus", RouteType::MiniBus("1".into())),
            ("train", RouteType::Train("1".into())),
            ("plane", RouteType::Plane("1".into())),
            ("festival", RouteType::Festival("1".into())),
            ("eventbus", RouteType::EventBus("1".into())),
            ("ferry", RouteType::Ferry("1".into())),
            ("aquabus", RouteType::Aquabus("1".into())),
            ("hovercraft", RouteType::Unknown("1".into())),
        ];
        for (transport, expected) in cases {
            let route_type = RouteType::from((transport.to_string(), "1".to_string()));
            assert_eq!(route_type, expected);
            assert_eq!(route_type.get_route(), "1");
        }
    }
}
