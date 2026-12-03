# Planned features

The trip view, favourites and search are built. Each section lists what has been decided, what's still open,
and the expected results on the test network in [`testdata/`](../testdata/README.md),
ready to become tests.

Rules that stay in force:

- **Fresh data first.** Before using the cached stops and routes, the app checks the
  server for a newer version. There is no stale-first background refresh.
- **One row per route.** Each stop shows one row per route type (one `Bus 5` row),
  with all of that route's variants merged into it.
- **The live feed is authoritative.** Every departure it returns is shown. Countdowns
  come only from live data, and timetable-only times are underlined.

## Trip view: times at the following stops (built)

**Use case:** "My bus comes in 3 minutes and I'm riding 5 stops. When do I arrive?"

Built in `src/components/trip_stops.rs`, with the trip chosen in `build_rows`
(`src/components/stop.rs`) and loaded by `db::trip_stops`.

### How it works

- Tapping a departure **row** opens an accordion under it with the trip of the row's
  **next departure**: the one its countdown counts down to, or else its first time.
  Individual times aren't tappable. **Several rows** can be open at once.
- The list shows **5 stops at a time** and scrolls. It opens with **your stop at the
  top**. The stops before it are **greyed out** above, and the stops after it run **to
  the end of the line**.
- **Your stop's line** shows what the row shows: the countdown when live, otherwise the
  clock time.
- **Following stops** show the timetable's clock time. When the live feed says the bus
  is late, each one gets **`+N`**. Early buses get no marker. The delay is the current
  one, applied to every stop as an indication: a bus can catch up or fall further behind.
- **No timetable trip** (a run only the feed knows): "No timetable for this departure".
- **Trip ending at your stop** (a terminus, or the end of a loop): the list still shows
  the trip, with your stop as its last line and "Ends here" in place of the time.
- **Two variants at the same minute:** the one with the lower variant id opens.
- As the row's next departure changes, an open accordion follows it to the new trip.

### Matching a row to a trip

Timetable entries carry their `trip_id` and the stop's position (`seq`), so a row knows
its trip directly. A live departure is matched by route type and scheduled minute at the
stop: the feed's `ScheduleTimeInSeconds / 60` uses the same minute numbering as the
timetable, which keeps counting past midnight (00:01 is minute 1441). A late bus whose
scheduled minute has already passed still matches its own trip. The delay is
`ExpectedTimeInSeconds / 60` minus the scheduled minute.

### Still open

- **Buses that continue after the terminus.** Many buses in Tallinn turn around at the
  terminus and continue in the opposite direction, so you can board there. In the feed,
  the same route's next departure from that stop (or its same-named platform) usually
  leaves 0–5 minutes after the arrival, but the feed doesn't say which vehicle runs which
  trip. This needs testing in the field first, and will most likely need a hardcoded
  list of stops where buses continue rather than going to the depot. Until then, the
  trip just ends there.
- **Arrival or departure:** `routes.txt` has one time per stop, which in practice is the
  departure time. The view just shows "the time".

### Expected results on the test network

Wednesday is day 20789. Delays come from `testdata/departures.txt`.

| # | Stop, time | Tap | Next departure | Expected list | Delay |
|---|---|---|---|---|---|
| 1 | Viru, Wed 07:55 | Bus 5 | 08:00, live | Viru 08:00 → Kaubamaja 08:02 → Linnahall 08:07 → Kadriorg 08:12 | +1 min |
| 2 | Viru, Wed 07:55 | T1 | 07:50, late, scheduled time passed | Viru 07:50 → Kadriorg 07:54 | +8 min |
| 3 | Viru, Wed 07:55 | Bus 73 | 08:10, live only | "No timetable for this departure" | – |
| 4 | Kaubamaja, Wed 07:55 | Bus 5 | 08:02, timetable | Kaubamaja 08:02 → Linnahall 08:07 → Kadriorg 08:12 | none |
| 5 | Kaubamaja, Wed 08:05 | Bus 5 | 08:17, short variant `a-b1` | Kaubamaja 08:17 → Linnahall 08:22 (end of that variant) | none |
| 6 | Viru, Wed 23:45 | Bus 5 | 23:50 | Viru 23:50 → Kaubamaja 23:52 → Linnahall 23:57 → Kadriorg 00:04 | none |
| 7 | Viru, Sat 08:00 | Bus 9 | 10:00, loop | Viru 10:00 → Ringi 10:05 → Ringi lõpp 10:10 → Viru 10:15 | none |
| 8 | Viru, Wed 10:12 | Bus 9 | 10:15, end of loop | Viru 10:00 → Ringi → Ringi lõpp greyed, Viru "Ends here" | none |
| 9 | Kadriorg, Wed 23:55 | Bus 5 | 00:04, terminus | Earlier stops greyed, Kadriorg "Ends here" | none |
| 10 | Viru, Thu 24 Dec 08:00 | T1 | 10:10, Sunday timetable | Viru 10:10 → Kadriorg 10:14 | none |
| 11 | Viru, Wed 07:55 | T1 | Must not pick the expired 08:05 trip | (covered by row 2) | |

## Favourites

Built.

### Decided

- **What:** a stop, meaning one platform by stop id (for example `10001-1`). Stop names
  repeat across platforms: 10001-2 is also "Viru".
- **Star:** the star in a stop's header adds or removes it, on either tab. It is filled
  for a favourite.
- **Where:** a Favourites tab in a bottom bar, next to the Nearby tab (the main page).
  The main page is unchanged apart from the filled stars.
- **Tab content:** the same stop cards as the main page, with live rows and trip drawers,
  wherever the user is. Nearest first. Without a location the cards show no distance and
  go by name.
- **Storage:** `favourites.txt` in the app's **data** directory, one stop id per line in
  the order added. Not the cache directory, because Android and cleanup tools clear caches.
- **A favourite missing from a newer `stops.txt`:** it is kept in the file in case it
  comes back, not shown, and a warning goes to the log.

### Test network notes

- Covered by tests in `db.rs`, `use_stops.rs` and `use_departures.rs`:
  - Kadriorg (10011-1) is out of range of the centre but is still found;
  - Viru's two platforms stay apart;
  - an unknown id is skipped.

## Stop search

Built.

### Decided

- **Where:** a third tab, Search, in the bottom bar.
- **What it searches:** stop names, stop ids (`10401-1`) and SIRI ids (`1218`). Only stops
  that a route serves, as on Nearby. The two platforms of a stop are separate results,
  because they have different departures.
- **Matching:**
  - case- and accent-insensitive;
  - names forgive typos: none up to 3 letters, 1 for 4–6 letters, 2 for 7 or more
    (Damerau–Levenshtein against the name from each word start, so a swap is one);
  - ids match exactly, anywhere in the id.
- **Ranking:**
  1. a word start in the name, or an id prefix;
  2. a match anywhere in the name or id;
  3. a typo match, fewest typos first.

  Alphabetical within each group, at most 50 results.
- **Results:** a row per stop with its id and the routes that stop there (from the
  timetable database), plus the favourite star. Tapping a result opens the same departure
  rows as a stop card below it. Its timetable and live departures load only while it is
  open.
- **State:** the query and the opened results survive tab switches.
- **Index:** read from the database once, the first time the Search tab opens after the
  timetables are ready. On the real feeds, 1,122 stops index in 3.5 ms and a search takes
  at most 0.54 ms (`bench_speed`, steps 5 and 6).

### Expected results on the test network

Covered by tests in `src/utils/search.rs`.

| Query | Result |
|---|---|
| `viru` | Viru 10001-1, Viru 10001-2 |
| `VIRU` | Same as `viru` |
| `parnu`, `mnt` | Pärnu mnt depoo |
| `ringi` | Ringi, then Ringi lõpp |
| `kadriog`, `kadirorg` | Kadriorg (one typo) |
| `ka` | Kadriorg, Kaubamaja (no typos allowed in short queries) |
| `10011`, `1011` | Kadriorg, by stop id and by SIRI id |
| `tuhi` | Nothing: no route serves Tühi peatus |
| `vigane` | Nothing: that row has a bad latitude and isn't parsed |
| (empty) | Nothing; the page shows a hint instead |
