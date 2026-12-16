use rusqlite::{Connection, params};
use serde::Serialize;
use std::{collections::HashMap, path::PathBuf};

use crate::utils::{
    text_utils::parse_csv_line,
    transit::{
        cache::{self, LoadError},
        db::{self, Feed},
    },
};

static STOPS_URL: &str = "https://transport.tallinn.ee/data/stops.txt";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stop {
    pub stop_id: String,
    pub siri_id: String,
    pub lat: f64,
    pub lon: f64,
    pub name: String,
}

/// A stop as the stop cards show it: a served stop near the user, or a
/// favourite.
#[derive(Debug, Clone, PartialEq)]
pub struct StopRadius {
    pub stop_id: String,
    pub siri_id: String,
    pub name: String,
    /// The stop across the road, where the same routes run the other way,
    /// when there is exactly one. See [`crate::utils::transit::sisters`].
    pub sister_id: Option<String>,
    /// Metres from the user, when their location is known.
    pub distance: Option<u64>,
}

/// Brings the stops in the database at `db_path` up to date with the server.
/// See [`cache::refresh`].
pub async fn refresh_stops(db_path: PathBuf, force: bool) -> Result<cache::Refreshed, LoadError> {
    blocking::unblock(move || {
        cache::refresh(
            Feed::Stops,
            STOPS_URL,
            "ID;SiriID;",
            &db_path,
            force,
            import_stops,
        )
    })
    .await
}

/// Parses a `stops.txt` body and replaces the stops in the database with it.
pub(crate) fn import_stops(conn: &mut Connection, body: String) -> Result<(), LoadError> {
    let stops = parse_stops(body);
    db::replace_feed(conn, Feed::Stops, |tx| {
        let mut insert = tx.prepare(
            "INSERT INTO stops (id, siri_id, name, lat, lon) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for stop in stops.values() {
            insert.execute(params![
                stop.stop_id,
                stop.siri_id,
                stop.name,
                stop.lat,
                stop.lon
            ])?;
        }
        Ok(())
    })?;
    Ok(())
}

pub fn parse_stops(data: String) -> HashMap<String, Stop> {
    let mut lines = data.lines();

    let header: Vec<&str> = lines
        .next()
        .unwrap()
        .trim_start_matches('\u{feff}')
        .split(';')
        .collect();

    let id_index = header.iter().position(|x| *x == "ID").unwrap();
    let siri_index = header.iter().position(|x| *x == "SiriID").unwrap();
    let lat_index = header.iter().position(|x| *x == "Lat").unwrap();
    let lon_index = header.iter().position(|x| *x == "Lng").unwrap();
    let name_index = header.iter().position(|x| *x == "Name").unwrap();

    let header_len = header.len();
    let mut previous_parts = vec![String::new(); header_len];

    let mut stops = HashMap::new();
    for (i, line) in lines.enumerate() {
        if i == 0 {
            continue;
        }

        if line.starts_with("#") {
            continue;
        }

        let mut parts = parse_csv_line(line, ';');

        if parts.len() < header_len {
            parts.resize(header_len, "".to_string());
        }

        for (j, part) in parts.iter_mut().enumerate() {
            if part.trim().is_empty() {
                *part = previous_parts[j].clone();
            } else {
                previous_parts[j] = part.clone();
            }
        }

        let siri_id = parts[siri_index].clone();
        let stop_id = parts[id_index].clone();
        let lat = match parts[lat_index].parse::<u64>() {
            Ok(lat) => lat as f64 / 100_000.0,
            Err(_) => {
                log::warn!("Error parsing: {} lat: {}", siri_id, parts[lat_index]);
                continue;
            }
        };
        let lon = match parts[lon_index].parse::<u64>() {
            Ok(lon) => lon as f64 / 100_000.0,
            Err(_) => {
                log::warn!("Error parsing: {} lon: {}", siri_id, parts[lon_index]);
                continue;
            }
        };
        let name = parts[name_index].clone();

        stops.insert(
            stop_id.clone(),
            Stop {
                stop_id,
                siri_id,
                lat,
                lon,
                name,
            },
        );
    }

    stops
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_fixtures;

    #[test]
    fn stops_parse_with_coordinates_and_carried_over_names() {
        let stops = test_fixtures::stops();

        let viru = &stops["10001-1"];
        assert_eq!(viru.siri_id, "1001");
        assert_eq!(viru.name, "Viru");
        assert_eq!((viru.lat, viru.lon), (59.437, 24.7536));

        // The opposite platform leaves its name empty and inherits it.
        let opposite = &stops["10001-2"];
        assert_eq!(opposite.name, "Viru");
        assert_eq!(opposite.siri_id, "1002");

        assert_eq!(stops["10003-1"].name, "Tühi peatus");
        assert_eq!(stops["10012-1"].name, "Pärnu mnt depoo");
    }

    #[test]
    fn rows_with_bad_coordinates_and_comments_are_skipped() {
        let stops = test_fixtures::stops();
        assert!(!stops.contains_key("10005-1"));
        assert!(!stops.keys().any(|id| id.starts_with('#')));
        // Area rows (an `a` prefix and no siri id) parse like stops; they are
        // never served by a route, so the radius filter drops them.
        assert_eq!(stops["aK1"].siri_id, "");
    }

    #[test]
    fn importing_again_replaces_the_stops() {
        let mut conn = test_fixtures::db();
        import_stops(&mut conn, test_fixtures::STOPS_TXT.to_string()).unwrap();
        let count: i64 = conn
            .query_row("SELECT count(*) FROM stops", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, test_fixtures::stops().len() as i64);
    }
}
