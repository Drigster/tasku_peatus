# Benchmark: timetables in SQLite

Compares the timetable data layer before and after moving it from `revision` files to
SQLite. The desktop numbers come from `src/bench.rs`, run on one fixed snapshot of the real
feeds downloaded on 2026-12-03 (`stops.txt` 209 KB, `routes.txt` 359 KB). The phone
numbers come from the startup logs on a Galaxy Note 20 Ultra (release build).

How to run it is described at the top of `src/bench.rs`. Each run also writes every row
it builds to `bench-data/rows-<implementation>.txt`, so the two implementations can be
diffed to show they produce the same rows.

## Before: `revision` files, per-stop time lists

Commit `test: add timetable benchmark` on `feat/sqlite-timetables`. The desktop is a
release build: first run, then the median of the remaining runs.

| Step | First | Median |
|---|---|---|
| 1. Import both feeds (parse + write cache, no network) | 28.7 ms | 20.2 ms |
| 2. Start with a cache (read, decode, attach routes) | 3.4 ms | 3.5 ms |
| 3. Nearby stops, 150 m (any of the 4 points) | 0.02–0.04 ms | 0.019 ms |
| 4. Rows for all nearby stops (worst point and time: Balti jaam, Sat 12:00, 28 rows) | 0.015 ms | 0.011 ms |
| 5. Memory held after start | 3.8 MiB | |
| Cache on disk | 3.1 MiB | |

Phone, six cold starts with the cache up to date:

| Step | Range |
|---|---|
| Server check (`HEAD`, stops and routes in parallel) | 38–63 ms |
| Read the stops cache | 3–6 ms |
| Read the routes cache | 12–32 ms |
| Timetables ready, from app start | 157–212 ms (median ~165 ms) |
| First departure rows, from app start | 158–213 ms |

## After: SQLite, trip-based

To be filled in after the conversion.
