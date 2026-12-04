//! A stop's sister: the stop across the road, where the same routes run the
//! other way. The feed doesn't say which stop that is (only 20 stops share a
//! number with another, like 10001-1 and 10001-2), so it is worked out from
//! the timetable data.
//!
//! A sister has the same name as the stop, is within [`MAX_SISTER_METERS`]
//! of it, and shares a route with it that runs the other way there. A stop
//! gets a sister only when exactly one stop fits; where several do, as at a
//! junction with three or four platforms, it gets none.
//!
//! The other methods in [`Candidates`] aren't used for the sister. They're
//! there for the report that compares them, see [`tests::sister_report`].

use std::collections::{HashMap, HashSet};

use geo::{Distance, Haversine, Point};
use rusqlite::{Connection, params};

/// How far apart a stop and its sister can be.
pub const MAX_SISTER_METERS: f64 = 400.0;

/// Two directions are opposite when they are more than 120° apart: the cosine
/// of the angle between them is below this.
const OPPOSITE_COSINE: f64 = -0.5;

/// A stop and the stops each method would take as its sister, nearest first,
/// with their distance in metres.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidates {
    pub stop_id: String,
    pub name: String,
    /// The routes serving the stop, as "bus 5", in no particular order.
    pub routes: Vec<String>,
    /// Same name, within reach, a shared route running the other way: the
    /// method the sister comes from.
    pub same_name_opposite: Vec<(String, f64)>,
    /// The nearest stop with the same name, whichever way its routes run.
    pub nearest_same_name: Option<(String, f64)>,
    /// The nearest stop with a shared route running the other way, whatever
    /// its name.
    pub nearest_opposite: Option<(String, f64)>,
    /// Stops with the same number and another suffix, like 10001-2 for
    /// 10001-1, within reach.
    pub same_number: Vec<(String, f64)>,
}

impl Candidates {
    /// The stop's sister: the only stop the main method finds.
    pub fn sister(&self) -> Option<&str> {
        match self.same_name_opposite.as_slice() {
            [(sister, _)] => Some(sister),
            _ => None,
        }
    }
}

struct ServedStop {
    id: String,
    name: String,
    point: Point,
}

/// The candidates of every stop a route serves, ordered by stop id.
pub fn candidates(conn: &Connection) -> rusqlite::Result<Vec<Candidates>> {
    let mut statement = conn.prepare_cached(
        "SELECT id, name, lat, lon FROM stops
         WHERE trim(id) != ''
           AND EXISTS (SELECT 1 FROM variant_stops WHERE variant_stops.stop_id = stops.id)
         ORDER BY id",
    )?;
    let stops: Vec<ServedStop> = statement
        .query_map([], |row| {
            Ok(ServedStop {
                id: row.get(0)?,
                name: row.get(1)?,
                point: Point::new(row.get(3)?, row.get(2)?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let index: HashMap<&str, usize> = stops
        .iter()
        .enumerate()
        .map(|(i, stop)| (stop.id.as_str(), i))
        .collect();

    // Which way each route runs at each stop, as unit vectors: towards the
    // next stop, or from the previous one at the end of a variant.
    let mut headings: HashMap<(usize, String), Vec<(f64, f64)>> = HashMap::new();
    let mut statement = conn.prepare_cached(
        "SELECT vs.variant_id, v.transport, v.route_num, vs.stop_id
         FROM variant_stops vs
         JOIN variants v ON v.id = vs.variant_id
         ORDER BY vs.variant_id, vs.seq",
    )?;
    let mut rows = statement.query([])?;
    let mut variant: Option<i64> = None;
    let mut route = String::new();
    let mut sequence: Vec<usize> = Vec::new();
    let mut add_variant = |route: &str, sequence: &[usize]| {
        for (i, &stop) in sequence.iter().enumerate() {
            let (from, to) = match (i.checked_sub(1), sequence.get(i + 1)) {
                (_, Some(&next)) => (stop, next),
                (Some(previous), None) => (sequence[previous], stop),
                (None, None) => continue,
            };
            if let Some(heading) = heading(stops[from].point, stops[to].point) {
                headings
                    .entry((stop, route.to_string()))
                    .or_default()
                    .push(heading);
            }
        }
    };
    while let Some(row) = rows.next()? {
        let variant_id: i64 = row.get(0)?;
        if variant != Some(variant_id) {
            add_variant(&route, &sequence);
            sequence.clear();
            variant = Some(variant_id);
            route = format!("{} {}", row.get::<_, String>(1)?, row.get::<_, String>(2)?);
        }
        // A stop missing from the stops feed has no position.
        if let Some(&stop) = index.get(row.get_ref(3)?.as_str()?) {
            sequence.push(stop);
        }
    }
    add_variant(&route, &sequence);

    let mut routes: Vec<HashSet<&str>> = vec![HashSet::new(); stops.len()];
    for (stop, route) in headings.keys() {
        routes[*stop].insert(route);
    }
    let runs_opposite = |a: usize, b: usize| {
        routes[a].intersection(&routes[b]).any(|route| {
            let key = |stop: usize| (stop, route.to_string());
            let (Some(here), Some(there)) = (headings.get(&key(a)), headings.get(&key(b))) else {
                return false;
            };
            here.iter().any(|h| {
                there
                    .iter()
                    .any(|t| h.0 * t.0 + h.1 * t.1 < OPPOSITE_COSINE)
            })
        })
    };

    // Stops by latitude, so each one only looks at those within reach.
    let mut by_lat: Vec<usize> = (0..stops.len()).collect();
    by_lat.sort_by(|&a, &b| stops[a].point.y().total_cmp(&stops[b].point.y()));
    let reach_degrees = MAX_SISTER_METERS / 111_000.0;

    let mut all = Vec::with_capacity(stops.len());
    for (a, stop) in stops.iter().enumerate() {
        let lat = stop.point.y();
        let from = by_lat.partition_point(|&b| stops[b].point.y() < lat - reach_degrees);
        let mut near: Vec<(usize, f64)> = by_lat[from..]
            .iter()
            .take_while(|&&b| stops[b].point.y() <= lat + reach_degrees)
            .filter(|&&b| b != a)
            .map(|&b| (b, Haversine.distance(stop.point, stops[b].point)))
            .filter(|&(_, distance)| distance <= MAX_SISTER_METERS)
            .collect();
        near.sort_by(|x, y| x.1.total_cmp(&y.1).then(stops[x.0].id.cmp(&stops[y.0].id)));

        let named = |b: usize| stops[b].name == stop.name;
        let number = stop.id.rsplit_once('-').map(|(number, _)| number);
        let take = |(b, distance): &(usize, f64)| (stops[*b].id.clone(), *distance);
        let mut stop_routes: Vec<String> = routes[a].iter().map(|r| r.to_string()).collect();
        stop_routes.sort();
        all.push(Candidates {
            stop_id: stop.id.clone(),
            name: stop.name.clone(),
            routes: stop_routes,
            same_name_opposite: near
                .iter()
                .filter(|(b, _)| named(*b) && runs_opposite(a, *b))
                .map(take)
                .collect(),
            nearest_same_name: near.iter().find(|(b, _)| named(*b)).map(take),
            nearest_opposite: near.iter().find(|(b, _)| runs_opposite(a, *b)).map(take),
            same_number: near
                .iter()
                .filter(|(b, _)| {
                    number.is_some() && stops[*b].id.rsplit_once('-').map(|(n, _)| n) == number
                })
                .map(take)
                .collect(),
        });
    }
    Ok(all)
}

/// The unit vector from `from` to `to`, on a local flat map in metres. `None`
/// when they are at the same place.
fn heading(from: Point, to: Point) -> Option<(f64, f64)> {
    let x = (to.x() - from.x()) * from.y().to_radians().cos();
    let y = to.y() - from.y();
    let length = x.hypot(y);
    (length > 0.0).then(|| (x / length, y / length))
}

/// Works out every stop's sister again and stores them in `stop_sisters`.
/// Run in the transaction that replaces a feed, since sisters depend on both.
pub(crate) fn refresh_sisters(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM stop_sisters", [])?;
    let mut insert =
        conn.prepare_cached("INSERT INTO stop_sisters (stop_id, sister_id) VALUES (?1, ?2)")?;
    for stop in candidates(conn)? {
        if let Some(sister) = stop.sister() {
            insert.execute(params![stop.stop_id, sister])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures;

    use rusqlite::OptionalExtension;

    fn sister_of(conn: &Connection, stop_id: &str) -> Option<String> {
        conn.query_row(
            "SELECT sister_id FROM stop_sisters WHERE stop_id = ?1",
            [stop_id],
            |row| row.get(0),
        )
        .optional()
        .unwrap()
    }

    #[test]
    fn the_platforms_across_the_road_are_sisters() {
        // Bus 5 leaves Viru northwards from 10001-1 and comes back south to
        // 10001-2, which inherits the name Viru.
        let conn = test_fixtures::db();
        assert_eq!(sister_of(&conn, "10001-1").as_deref(), Some("10001-2"));
        assert_eq!(sister_of(&conn, "10001-2").as_deref(), Some("10001-1"));
    }

    #[test]
    fn a_stop_served_both_ways_from_one_platform_has_no_sister() {
        // Linnahall's one platform serves bus 5 both ways, and Kaubamaja has
        // no stop of its name nearby.
        let conn = test_fixtures::db();
        assert_eq!(sister_of(&conn, "10010-1"), None);
        assert_eq!(sister_of(&conn, "10002-1"), None);
    }

    #[test]
    fn several_fitting_stops_give_no_sister() {
        let stop = |ids: &[&str]| Candidates {
            stop_id: "1-1".into(),
            name: "Ristmik".into(),
            routes: Vec::new(),
            same_name_opposite: ids.iter().map(|id| (id.to_string(), 100.0)).collect(),
            nearest_same_name: None,
            nearest_opposite: None,
            same_number: Vec::new(),
        };
        assert_eq!(stop(&["2-1"]).sister(), Some("2-1"));
        assert_eq!(stop(&["2-1", "3-1"]).sister(), None);
        assert_eq!(stop(&[]).sister(), None);
    }

    /// Writes every served stop's candidates from the real feeds in
    /// `bench-data/` (see `src/bench.rs`) to `docs/stop-sisters.csv`, for
    /// checking by hand. `TASKU_BENCH_DATA` overrides the folder.
    ///
    /// ```sh
    /// cargo test --release sister_report -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore]
    fn sister_report() {
        let dir = std::env::var_os("TASKU_BENCH_DATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bench-data"));
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let mut conn = crate::utils::transit::db::open_in_memory().unwrap();
        crate::utils::transit::parsers::stops::import_stops(&mut conn, read("stops.txt")).unwrap();
        crate::utils::transit::parsers::routes::import_routes(&mut conn, read("routes.txt"))
            .unwrap();

        let all = candidates(&conn).unwrap();
        let names: HashMap<&str, &str> = all
            .iter()
            .map(|stop| (stop.stop_id.as_str(), stop.name.as_str()))
            .collect();
        let one = |(id, distance): &(String, f64)| {
            format!("{id} {} ({distance:.0} m)", names[id.as_str()])
        };
        let list = |found: &[(String, f64)]| found.iter().map(one).collect::<Vec<_>>().join(" | ");
        let field = |text: &str| format!("\"{}\"", text.replace('"', "\"\""));

        let mut csv = String::from(
            "stop_id,name,routes,status,app_sister,same_name_opposite_direction,\
             nearest_same_name,nearest_opposite_direction_any_name,same_number,correct,map\n",
        );
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for stop in &all {
            let status = match (stop.same_name_opposite.len(), &stop.nearest_opposite) {
                (1, _) => "one",
                (0, Some(_)) => "only other names",
                (0, None) => "none",
                _ => "several",
            };
            *counts.entry(status).or_default() += 1;
            let (lat, lon): (f64, f64) = conn
                .query_row(
                    "SELECT lat, lon FROM stops WHERE id = ?1",
                    [&stop.stop_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            let row = [
                stop.stop_id.clone(),
                stop.name.clone(),
                stop.routes.join(" | "),
                status.to_string(),
                stop.sister().unwrap_or_default().to_string(),
                list(&stop.same_name_opposite),
                stop.nearest_same_name.as_ref().map(one).unwrap_or_default(),
                stop.nearest_opposite.as_ref().map(one).unwrap_or_default(),
                list(&stop.same_number),
                String::new(),
                format!("https://www.openstreetmap.org/?mlat={lat}&mlon={lon}#map=18/{lat}/{lon}"),
            ];
            csv.push_str(
                &row.iter()
                    .map(|text| field(text))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            csv.push('\n');
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/stop-sisters.csv");
        std::fs::write(&out, csv).unwrap();
        println!("{} stops written to {}", all.len(), out.display());
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort();
        println!("{counts:?}");
    }
}
