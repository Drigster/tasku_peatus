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

Commit `feat(transit): store timetables in SQLite, keeping whole trips`. Same snapshot,
same machine. **The rows are identical:** `diff bench-data/rows-revision.txt
bench-data/rows-sqlite.txt` is empty for all 167 rows (4 places × 3 times).

| Step | Before (median) | After (median) | Change |
|---|---|---|---|
| 1. Import both feeds | 20.2 ms | 142 ms | 7× slower |
| 2. Start with a cache | 3.5 ms | 0.11 ms | 30× faster |
| 3. Nearby stops, 150 m | 0.019 ms | 0.005–0.008 ms | 2–3× faster |
| 4. Rows for all nearby stops, first time (includes loading their timetables) | 0.001–0.011 ms | 0.52–1.68 ms | slower, once per stop coming into range |
| 4b. Rows on later renders (timetables already loaded) | 0.001–0.011 ms | 0.001–0.017 ms | about the same |
| 5. Memory held after start | 3.8 MiB | 0.3 MiB | 13× less |
| Cache on disk | 3.1 MiB | 7.4 MiB | 2.4× larger |

What the numbers mean for the app:

- **Startup without a download** (the usual case) skips loading 3 MB of routes. That
  saves ~3 ms on the desktop, and 15–40 ms on the phone (see below).
- **An import** runs only when the server has a new timetable, usually once a week or so.
  It's slower, but it was already a download plus parse.
- **The first rows of a stop** need its timetable from the database: 0.2–0.5 ms per stop,
  off the UI thread. Later renders cost the same as before.

### Layout tried first

The first schema keyed `stop_times` by `(stop_id, minute, trip_id, seq)`, with a second
index on `(trip_id, seq)` for the trip view. It came out at 22.0 MiB with a 370 ms import:
each half was 10.5 MiB, because of the repeated stop id text and inserts arriving out of
key order. Keying `stop_times` by `(trip_id, seq)` and finding a stop's trips through
`variant_stops` cut that to 7.4 MiB and 142 ms, with the same query time.

### Desktop app, end to end (real server, release build)

| Run | Timetables ready | First rows |
|---|---|---|
| First start, both feeds downloaded and imported (stops 8 ms, routes 159 ms) | 264 ms | 267 ms |
| Database up to date | 63 ms | 67 ms |
| Offline, with a database | 37 ms | 41 ms |

### Phone

To be measured on the Note 20 (it was disconnected). The APK grew from 24.0 MB to
25.7 MB (26,907,935 bytes) with SQLite bundled.
