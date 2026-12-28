use blocking::unblock;
use chrono::Utc;
use serde::Serialize;
use std::{collections::HashMap, time::Duration};

use crate::utils::{http, text_utils::parse_csv_line, transit::parsers::routes::RouteType};

/// How long to wait for the live departures before giving up, so a lost
/// connection can't stop the refreshes.
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Departure {
    pub expected_time: u32,
    pub scheduled_time: u16,
    pub destination_name: String,
    pub until: u32,
    pub extra_data: Option<String>,
}

//                            siri_id
pub type Departures = HashMap<String, HashMap<RouteType, Vec<Departure>>>;

/// Fetches one chunk of stops. Separate so the chunks can be in flight at the
/// same time instead of one blocking round trip after another.
async fn fetch_chunk(chunk: Vec<String>) -> Result<(Vec<String>, String), String> {
    unblock(move || {
        let url = format!(
            "https://transport.tallinn.ee/siri-stop-departures.php?stopid={}&time={}",
            chunk.join(","),
            Utc::now().timestamp_millis()
        );
        log::debug!("Fetching departures: {url}");

        let mut response = http::get(&url)
            .config()
            .timeout_global(Some(TIMEOUT))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;

        Ok((chunk, body))
    })
    .await
}

pub async fn get_departures(
    siri_ids: Vec<String>,
) -> Result<(Departures, u32), Box<dyn std::error::Error>> {
    if siri_ids.is_empty() {
        return Err("No stops".into());
    }

    // `unblock` schedules onto the thread pool as soon as the task is created,
    // so starting every chunk before awaiting any of them puts the requests in
    // flight together. With ~20 stops in radius this turns four serialized
    // round trips per refresh into one.
    let fetches: Vec<_> = siri_ids
        .chunks(5)
        .map(|chunk| fetch_chunk(chunk.to_vec()))
        .collect();

    let mut responses = Vec::with_capacity(fetches.len());
    for fetch in fetches {
        responses.push(fetch.await?);
    }

    let departures = unblock(move || parse_departures(&responses))
        .await
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;

    Ok(departures)
}

/// Parses the SIRI departures responses, one `(requested siri ids, body)` pair
/// per chunk, into departures by stop and route, plus the number of seconds to
/// wait before the next refresh.
pub(crate) fn parse_departures(
    responses: &[(Vec<String>, String)],
) -> Result<(Departures, u32), String> {
    let mut departures: Departures = HashMap::new();

    let mut next_update: u32 = u32::MAX;

    for (chunk, data) in responses {
        let data = data.trim_start_matches('\u{feff}');

        if data.is_empty() || data.starts_with("ERROR") {
            return Err("API ERROR".to_string());
        }

        let mut lines = data.lines();

        // A captive portal or proxy can answer with a web page instead of
        // the feed, so a missing column is an error, not a panic.
        let header: Vec<&str> = lines
            .next()
            .unwrap_or_default()
            .trim_start_matches('\u{feff}')
            .split(',')
            .collect();
        let column = |name: &str| {
            header
                .iter()
                .position(|x| *x == name)
                .ok_or_else(|| format!("Unexpected departures response: no {name} column"))
        };

        let type_index = column("Transport")?;
        let route_index = column("RouteNum")?;
        let expected_time_index = column("ExpectedTimeInSeconds")?;
        let scheduled_time_index = column("ScheduleTimeInSeconds")?;
        let dirsection_index = 4;
        let until_index = 5;
        let extra_data_index = 6;

        let mut current_stop_siri_id = Option::<String>::None;
        for line in lines {
            if line.starts_with("#") {
                continue;
            }
            let parts = parse_csv_line(line, ',');

            let row_type = parts.get(type_index);
            if row_type.is_none() {
                continue;
            }
            let row_type = row_type.unwrap();

            if row_type == "stop" && parts.len() >= 2 {
                current_stop_siri_id = chunk.iter().find(|e| *e == parts.get(1).unwrap()).cloned();
                continue;
            } else if current_stop_siri_id.is_none() {
                continue;
            }

            let number = |index: usize| parts.get(index)?.parse::<u32>().ok();
            let (
                Some(route),
                Some(expected_time),
                Some(scheduled_time),
                Some(direction),
                Some(until),
            ) = (
                parts.get(route_index),
                number(expected_time_index),
                number(scheduled_time_index),
                parts.get(dirsection_index),
                number(until_index),
            )
            else {
                log::warn!("Skipping malformed departure: {line}");
                continue;
            };
            let departure_type = RouteType::from((row_type.clone(), route.clone()));
            // scheduled time is in seconds by default, convert to minutes to match routes
            let scheduled_time = (scheduled_time / 60) as u16;
            let direction = direction.clone();
            let extra_data = parts
                .get(extra_data_index)
                .map(String::as_str)
                .unwrap_or("")
                .to_string();

            if next_update > until {
                next_update = until;
            }

            // Allocate the key only on first insert, rather than cloning
            // the siri id for every departure row.
            let siri_id = current_stop_siri_id.as_deref().unwrap();
            if !departures.contains_key(siri_id) {
                departures.insert(siri_id.to_string(), HashMap::new());
            }

            departures
                .get_mut(siri_id)
                .unwrap()
                .entry(departure_type)
                .or_default()
                .push(Departure {
                    expected_time,
                    scheduled_time,
                    destination_name: direction,
                    until,
                    extra_data: Some(extra_data),
                });
        }
    }

    if next_update > 300 {
        next_update = 60;
    } else if next_update > 60 {
        next_update = 30;
    } else {
        next_update = 15;
    }

    Ok((departures, next_update))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures;

    fn chunk(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    const HEADER: &str =
        "Transport,RouteNum,ExpectedTimeInSeconds,ScheduleTimeInSeconds,28500,version20201024";

    #[test]
    fn live_departures_parse_per_stop_and_route() {
        let departures = test_fixtures::live_departures();

        // Kaubamaja (1003) was requested but has no block; 9999 was not
        // requested, so its block is ignored.
        assert_eq!(departures.keys().collect::<Vec<_>>(), ["1001"]);

        let viru = &departures["1001"];
        assert_eq!(viru.len(), 3);

        let tram = &viru[&RouteType::Tram("T1".into())];
        assert_eq!(tram.len(), 2);
        assert_eq!(
            tram[0],
            Departure {
                expected_time: 28680,
                scheduled_time: 470,
                destination_name: "Kadriorg".into(),
                until: 180,
                extra_data: Some(String::new()),
            }
        );
        assert_eq!(tram[1].scheduled_time, 500);

        let bus_73 = &viru[&RouteType::Bus("73".into())];
        assert_eq!(bus_73[0].destination_name, "Pärnu mnt depoo");
        assert_eq!(bus_73[0].extra_data.as_deref(), Some("Z"));
    }

    #[test]
    fn next_refresh_depends_on_the_soonest_departure() {
        let refresh = |until: u32| {
            let body = format!("{HEADER}\nstop,1\nbus,5,0,0,X,{until},\n");
            parse_departures(&[(chunk(&["1"]), body)]).unwrap().1
        };
        assert_eq!(refresh(301), 60);
        assert_eq!(refresh(300), 30);
        assert_eq!(refresh(61), 30);
        assert_eq!(refresh(60), 15);
        assert_eq!(refresh(0), 15);

        // No departures at all.
        let empty = parse_departures(&[(chunk(&["1"]), format!("{HEADER}\n"))]).unwrap();
        assert!(empty.0.is_empty());
        assert_eq!(empty.1, 60);

        assert_eq!(
            parse_departures(&[(
                chunk(&["1001", "1003"]),
                test_fixtures::DEPARTURES_TXT.into()
            )])
            .unwrap()
            .1,
            30
        );
    }

    #[test]
    fn scheduled_time_after_midnight_keeps_counting() {
        // The feed does not wrap at midnight, matching the timetable minutes.
        let body = format!("{HEADER}\nstop,1\nbus,5,86500,86466,X,40,\n");
        let (departures, _) = parse_departures(&[(chunk(&["1"]), body)]).unwrap();
        assert_eq!(
            departures["1"][&RouteType::Bus("5".into())][0].scheduled_time,
            1441
        );
    }

    #[test]
    fn chunks_are_merged() {
        let first = format!("{HEADER}\nstop,1\nbus,5,0,0,X,100,\n");
        let second = format!("\u{feff}{HEADER}\nstop,2\ntram,T1,0,0,Y,200,\n");
        let (departures, _) =
            parse_departures(&[(chunk(&["1"]), first), (chunk(&["2"]), second)]).unwrap();
        assert!(departures["1"].contains_key(&RouteType::Bus("5".into())));
        assert!(departures["2"].contains_key(&RouteType::Tram("T1".into())));
    }

    #[test]
    fn a_web_page_instead_of_the_feed_is_an_error() {
        let page = "<!DOCTYPE html>\n<html>Log in to the Wi-Fi</html>".to_string();
        let error = parse_departures(&[(chunk(&["1"]), page)]).unwrap_err();
        assert!(error.contains("Transport"), "{error}");
    }

    #[test]
    fn malformed_rows_are_skipped() {
        let body = format!("{HEADER}\nstop,1\nbus,5,soon,0,X,100,\nbus,5\nbus,7,0,0,Y,200,\n");
        let (departures, _) = parse_departures(&[(chunk(&["1"]), body)]).unwrap();
        assert_eq!(departures["1"].len(), 1);
        assert!(departures["1"].contains_key(&RouteType::Bus("7".into())));
    }

    #[test]
    fn error_responses_fail() {
        assert!(parse_departures(&[(chunk(&["1"]), "ERROR: bad stop".into())]).is_err());
        assert!(parse_departures(&[(chunk(&["1"]), String::new())]).is_err());
        assert!(parse_departures(&[(chunk(&["1"]), "\u{feff}".into())]).is_err());
    }
}
