# Planned features

Nothing here is built yet. Each section lists what has been decided, what's still open,
and the expected results on the test network in [`testdata/`](../testdata/README.md),
ready to become tests.

Rules that stay in force:

- **Fresh data first.** Before using the cached stops and routes, the app checks the
  server for a newer version. There is no stale-first background refresh.
- **One row per route.** Each stop shows one row per route type (one `Bus 5` row),
  with all of that route's variants merged into it.
- **The live feed is authoritative.** Every departure it returns is shown. Countdowns
  come only from live data, and timetable-only times are underlined.

## Trip view: times at the following stops

**Use case:** "My bus comes in 3 minutes and I'm riding 5 stops. When do I arrive?"

### Decided

- Tapping a departure **row** opens that row's **next departure**: the one its countdown
  or next time refers to. Individual times in the row aren't tappable.
- The view lists that trip's times at **every following stop, to the end of the line**.
- Times come from the **timetable**. They're probably shown as clock times (12:20),
  because a countdown would suggest live accuracy (see the open questions).
- If the live feed shows the vehicle running late, show **how the times might shift**.
  This is an indication next to the timetable time, not a replacement for it.

### Matching a row to a trip

The trip is identified by the route type, the stop, the next departure's scheduled
minute and the service day. Look for a trip of that route type that passes the stop at
that minute and runs that day. Live departures match the same way: the feed's
`ScheduleTimeInSeconds / 60` uses the same minute numbering as the timetable, which
keeps counting past midnight (00:01 is minute 1441).

A late bus whose scheduled minute has already passed still matches its own trip,
because matching uses the scheduled minute, not the expected one.

### Data: done

The timetables are in SQLite (`src/utils/transit/db.rs`), which keeps whole trips:

- **`variants`:** one per `routes.txt` row: route type, destination, name.
- **`variant_stops`:** each variant's ordered stops (`seq`). A loop lists its first stop
  twice.
- **`special_days`:** per variant, days that run another weekday's timetable (0 = not
  running).
- **`trips`:** variant, weekday bits, valid from/to.
- **`stop_times`:** one row per trip and stop position: `(trip_id, seq, minute)`.

Following a trip from the tapped stop is a lookup in `stop_times` by `trip_id`, joined to
`variant_stops` for the stop ids. `db::stop_timetable` finds a stop's trips through
`variant_stops`, so the trip behind a row's next departure is the one with that stop,
minute and service day. It doesn't return the trip id yet; the trip view will add it.
Favourites and search will use the same database.

### Open questions (ask before building)

1. **Your stop's own line:** should it show the timetable time plus the live expected
   time ("14:30, expected 14:33"), or match the countdown on the row you tapped?
2. **Early buses:** the feed can report negative delays. Show `−1`, or show only lateness?
3. **Arrival or departure:** `routes.txt` has one time per stop, which in practice is the
   departure time. Should the column just be called "time", or should the difference be
   made explicit?
4. **Earlier stops:** hide the stops before yours completely, or show them greyed out
   above it?
5. **Clock times or countdown** for the following stops. Clock times are the current
   leaning.
6. **Delay marker:** shift every following stop by the current delay (simplest), or
   something smarter? A bus can catch up or fall further behind.
7. **Route only the feed knows** (no matching timetable trip): what does tapping it show?
8. **Loop routes:** at the end of a loop the same stop comes up again. If the row's next
   time is the trip's final arrival back at this stop, there are no following stops.
   Should that pass count as a departure?
9. **Last stop of a line:** tapping a row at the terminus has nothing to list.
10. **Two variants at the same minute** at one stop: which one opens?

### Expected results on the test network

Wednesday is day 20789. Delays come from `testdata/departures.txt`.

| # | Stop, time | Tap | Next departure | Expected list | Delay |
|---|---|---|---|---|---|
| 1 | Viru, Wed 07:55 | Bus 5 | 08:00, live | Viru 08:00 → Kaubamaja 08:02 → Linnahall 08:07 → Kadriorg 08:12 | +1 min |
| 2 | Viru, Wed 07:55 | T1 | 07:50, late, scheduled time passed | Viru 07:50 → Kadriorg 07:54 | +8 min |
| 3 | Viru, Wed 07:55 | Bus 73 | 08:10, live only | No timetable trip (question 7) | – |
| 4 | Kaubamaja, Wed 07:55 | Bus 5 | 08:02, timetable | Kaubamaja 08:02 → Linnahall 08:07 → Kadriorg 08:12 | none |
| 5 | Kaubamaja, Wed 08:05 | Bus 5 | 08:17, short variant `a-b1` | Kaubamaja 08:17 → Linnahall 08:22 (end of that variant) | none |
| 6 | Viru, Wed 23:45 | Bus 5 | 23:50 | Viru 23:50 → Kaubamaja 23:52 → Linnahall 23:57 → Kadriorg 00:04 | none |
| 7 | Viru, Sat 08:00 | Bus 9 | 10:00, loop | Viru 10:00 → Ringi 10:05 → Ringi lõpp 10:10 → Viru 10:15 | none |
| 8 | Viru, Wed 10:12 | Bus 9 | 10:15, end of loop | Question 8 | none |
| 9 | Kadriorg, Wed 23:55 | Bus 5 | 00:04, terminus | Question 9 | none |
| 10 | Viru, Thu 24 Dec 08:00 | T1 | 10:10, Sunday timetable | Viru 10:10 → Kadriorg 10:14 | none |
| 11 | Viru, Wed 07:55 | T1 | Must not pick the expired 08:05 trip | (covered by row 2) | |

## Favourites

### Decided

- Wanted. Not designed yet.
- Store them in a small file in the app's **data** directory, not the cache directory,
  because Android and cleanup tools clear caches.
- The stop header already shows a star icon (`StopComponent`) that isn't wired up yet.

### Open questions

1. What can be favourited: a stop, or a route at a stop?
2. Where favourites appear: pinned at the top of the nearby list, on a separate page,
   or both? Do they show even when you're out of range?
3. Order: by distance, or user-defined?

### Test network notes

- Favourites are identified by stop ID (for example `10001-1`). Stop names repeat across
  platforms: 10001-2 is also "Viru".
- A favourite whose stop disappears from a newer `stops.txt` has to be handled.

## Stop search

### Decided

- Wanted. Search stop names in memory, since the stops are already loaded.
- Case-insensitive and accent-insensitive: store a lowercased, accent-free copy of each
  name once at load time.

### Open questions

1. Should stops that no route serves (like `Tühi peatus` in the test data) be
   searchable, or hidden as in the nearby list?
2. Should the opposite platforms of one stop (Viru 10001-1 and 10001-2) show as one
   result or two?
3. Search route numbers and destinations too, or only stop names?
4. Match only the start of a word, or anywhere in the name?

### Expected results on the test network

| Query | Expected |
|---|---|
| `viru` | Viru (10001-1, 10001-2, depending on question 2) |
| `VIRU` | Same as `viru` |
| `tuhi` | Tühi peatus, if unserved stops are searchable |
| `parnu` | Pärnu mnt depoo |
| `ringi` | Ringi, Ringi lõpp |
| `vigane` | Nothing: that row has a bad latitude and isn't parsed |
| (empty) | No results, or everything (to decide) |
