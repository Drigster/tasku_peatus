//! Timetable benchmark, run on a fixed snapshot of the real feeds so results
//! can be compared across changes to the data layer.
//!
//! ```sh
//! mkdir -p bench-data
//! curl -o bench-data/stops.txt https://transport.tallinn.ee/data/stops.txt
//! curl -o bench-data/routes.txt https://transport.tallinn.ee/data/routes.txt
//! cargo test --release bench_speed -- --ignored --nocapture
//! cargo test --release bench_memory -- --ignored --nocapture
//! ```
//!
//! Run the two separately: memory is measured as the growth of the process's
//! resident set, which earlier allocations would distort. `TASKU_BENCH_DATA`
//! overrides the snapshot folder (default `bench-data/` in the repo).
//! Results are recorded in `docs/benchmarks/sqlite.md`.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::components::ServiceClock;

/// Points the nearby-stop and row steps run at: central, a station, a
/// tram line and a suburb.
const POINTS: [(&str, f64, f64); 4] = [
    ("Viru", 59.4370, 24.7536),
    ("Balti jaam", 59.4400, 24.7372),
    ("Volta", 59.4445, 24.7235),
    ("Mustamäe", 59.3990, 24.6823),
];

const RADIUS_METERS: f64 = 150.0;

/// Wednesday morning, Wednesday late evening, Saturday noon.
const CLOCKS: [(&str, ServiceClock); 3] = [
    (
        "Wed 07:55",
        ServiceClock {
            now_minutes: 7 * 60 + 55,
            weekday: 3,
            today: 20789,
        },
    ),
    (
        "Wed 23:45",
        ServiceClock {
            now_minutes: 23 * 60 + 45,
            weekday: 3,
            today: 20789,
        },
    ),
    (
        "Sat 12:00",
        ServiceClock {
            now_minutes: 12 * 60,
            weekday: 6,
            today: 20792,
        },
    ),
];

struct Timing {
    first: Duration,
    median: Duration,
}

/// Runs `f` `runs` times. The first run is reported on its own, since that is
/// the one a user waits for; the median is over the rest.
fn measure<T>(runs: usize, mut f: impl FnMut() -> T) -> Timing {
    let started = Instant::now();
    std::hint::black_box(f());
    let first = started.elapsed();

    let mut times: Vec<Duration> = (1..runs.max(2))
        .map(|_| {
            let started = Instant::now();
            std::hint::black_box(f());
            started.elapsed()
        })
        .collect();
    times.sort();
    Timing {
        first,
        median: times[times.len() / 2],
    }
}

fn report(label: &str, timing: &Timing) {
    println!(
        "{label:<44} first {:>10.3} ms   median {:>10.3} ms",
        timing.first.as_secs_f64() * 1000.0,
        timing.median.as_secs_f64() * 1000.0
    );
}

fn snapshot_dir() -> PathBuf {
    std::env::var_os("TASKU_BENCH_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("bench-data"))
}

fn snapshot() -> (String, String) {
    let dir = snapshot_dir();
    let read = |name: &str| {
        fs::read_to_string(dir.join(name)).unwrap_or_else(|e| {
            panic!(
                "{}: {e}. Download the feeds first, see src/bench.rs",
                dir.join(name).display()
            )
        })
    };
    (read("stops.txt"), read("routes.txt"))
}

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tasku_bench_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .sum()
}

/// The process's resident set in KiB.
fn rss_kib() -> u64 {
    fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|value| value.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap_or(0)
}

#[test]
#[ignore = "benchmark: needs bench-data/, run with --release"]
fn bench_speed() {
    let (stops_txt, routes_txt) = snapshot();
    let dir = scratch_dir("speed");
    println!("\nimplementation: {}", imp::NAME);

    report(
        "1. import both feeds (no network)",
        &measure(10, || imp::import(&stops_txt, &routes_txt, &dir)),
    );
    println!("   cache on disk: {:.1} MiB", dir_size(&dir) as f64 / 1048576.0);

    report("2. start with a cache", &measure(30, || imp::start(&dir)));
    let data = imp::start(&dir);

    for (name, lat, lon) in POINTS {
        let timing = measure(1000, || imp::nearby(&data, lat, lon));
        let nearby = imp::nearby(&data, lat, lon);
        report(
            &format!("3. nearby stops at {name} ({} stops)", nearby.len()),
            &timing,
        );
    }

    // Every row built, as text, so runs of different implementations can be
    // diffed to show they produce the same rows.
    let mut dump = String::new();
    for (name, lat, lon) in POINTS {
        let nearby = imp::nearby(&data, lat, lon);
        for (clock_name, clock) in CLOCKS {
            let timing = measure(200, || {
                nearby
                    .iter()
                    .map(|stop| imp::rows(&data, &stop.stop_id, clock).len())
                    .sum::<usize>()
            });
            let mut count = 0;
            for stop in &nearby {
                for (route_type, times) in imp::rows(&data, &stop.stop_id, clock) {
                    count += 1;
                    let scheduled: Vec<String> = times
                        .scheduled_times
                        .iter()
                        .map(|time| {
                            format!(
                                "{}{}{}",
                                time.text,
                                if time.schedule_only { "" } else { "*" },
                                if time.to_depot { "D" } else { "" }
                            )
                        })
                        .collect();
                    dump += &format!(
                        "{name} {clock_name} {} {route_type:?} -> {} next={:?} [{}]\n",
                        stop.stop_id,
                        times.destination_name,
                        times.next_scheduled,
                        scheduled.join(", ")
                    );
                }
            }
            report(
                &format!("4. rows at {name}, {clock_name} ({count} rows)"),
                &timing,
            );
        }
    }
    let dump_path = snapshot_dir().join(format!("rows-{}.txt", imp::TAG));
    fs::write(&dump_path, dump).unwrap();
    println!("   rows written to {}", dump_path.display());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "benchmark: needs bench-data/, run on its own with --release"]
fn bench_memory() {
    let (stops_txt, routes_txt) = snapshot();
    let dir = scratch_dir("memory");
    imp::import(&stops_txt, &routes_txt, &dir);
    drop((stops_txt, routes_txt));

    let before = rss_kib();
    let data = imp::start(&dir);
    let after = rss_kib();
    std::hint::black_box(&data);

    println!("\nimplementation: {}", imp::NAME);
    println!(
        "5. memory held after start: {:.1} MiB (RSS {} -> {} KiB)",
        after.saturating_sub(before) as f64 / 1024.0,
        before,
        after
    );
    let _ = fs::remove_dir_all(&dir);
}

/// The code paths being measured. Each implementation of the data layer
/// provides the same four functions.
mod imp {
    use std::{
        collections::{HashMap, HashSet},
        fs,
        path::Path,
    };

    use revision::{from_slice, to_vec};

    use crate::{
        components::{DepartureTimes, ServiceClock, build_rows},
        utils::transit::{
            attach_routes, collect_depot_destinations,
            parsers::{
                routes::{RouteType, Routes, routes_from_feed},
                stops::{Stop, StopRadius, get_stops_in_radius, parse_stops},
            },
        },
    };

    pub const NAME: &str = "revision files, per-stop time lists";
    pub const TAG: &str = "revision";

    pub struct Loaded {
        stops: HashMap<String, Stop>,
        depot_destinations: HashSet<String>,
    }

    /// What `cache::load` does after a download: parse and write the cache.
    pub fn import(stops_txt: &str, routes_txt: &str, dir: &Path) {
        let stops = parse_stops(stops_txt.to_string());
        let routes = routes_from_feed(routes_txt.to_string());
        fs::write(dir.join("stops.dat"), to_vec(&stops).unwrap()).unwrap();
        fs::write(dir.join("routes.dat"), to_vec(&routes).unwrap()).unwrap();
    }

    /// What `use_stops` does before the first nearby-stop lookup.
    pub fn start(dir: &Path) -> Loaded {
        let mut stops: HashMap<String, Stop> =
            from_slice(&fs::read(dir.join("stops.dat")).unwrap()).unwrap();
        let routes: Routes = from_slice(&fs::read(dir.join("routes.dat")).unwrap()).unwrap();
        attach_routes(&mut stops, routes);
        let depot_destinations = collect_depot_destinations(&stops);
        Loaded {
            stops,
            depot_destinations,
        }
    }

    pub fn nearby(data: &Loaded, lat: f64, lon: f64) -> Vec<StopRadius> {
        get_stops_in_radius(&data.stops, lat, lon, super::RADIUS_METERS)
    }

    pub fn rows(
        data: &Loaded,
        stop_id: &str,
        clock: ServiceClock,
    ) -> Vec<(RouteType, DepartureTimes)> {
        build_rows(&data.stops[stop_id], None, &data.depot_destinations, clock)
    }
}
