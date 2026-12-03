# Test data

A small transit network in the real feed formats. Unit tests load it through
`src/test_fixtures.rs`, which imports `stops.txt` and `routes.txt` into an in-memory
timetable database with the app's own import code. If you change a file here, update the
tests that depend on it.

| File | Format | Contents |
|---|---|---|
| `stops.txt` | `transport.tallinn.ee/data/stops.txt` | 13 stops and 2 area rows around Viru |
| `routes.txt` | `transport.tallinn.ee/data/routes.txt` | 2 SpecialDates groups, 5 routes, 7 variants |
| `routes_real_excerpt.txt` | same | One variant copied from the real feed (bus 5 Männiku–Viru), to catch format drift |
| `departures.txt` | `siri-stop-departures.php` response | Live departures at Viru, requested for siri ids 1001 and 1003 |

All files start with a UTF-8 BOM, like the real ones.

## Dates and times used by the tests

Feed day numbers count days since 1970-01-01.

| Day number | Date | Use |
|---|---|---|
| 20000 | 2024-10-04 | `valid_from` of every trip |
| 20005 | 2024-10-09 | `valid_to` of the expired tram trip |
| 20789 | Wed 2026-12-02 | Ordinary workday. A network-wide SpecialDates row lists it, and that row must be ignored |
| 20792 | Sat 2026-12-05 | Weekend |
| 20811 | Thu 2026-12-24 | In group 1 only |
| 20812 | Fri 2026-12-25 | In groups 1 and 2 |

Group 1 is days 20811, 20812, 20813 and 20820. Group 2 is day 20812.

The live feed is a snapshot taken on Wednesday at 07:55 (28500 s).

## Stops

Distances are from Viru, 59.43700 N, 24.75360 E.

| ID | Siri | Name | Distance | Covers |
|---|---|---|---|---|
| aV1 | – | Viru (area) | 0 m | First data row. `parse_stops` skips it, as it skips every first row |
| aK1 | – | Kaubamaja (area) | 111 m | Area row with no routes, so it's hidden from the radius |
| 10001-1 | 1001 | Viru | 0 m | Main stop: four route types, live data |
| 10001-2 | 1002 | *(empty → Viru)* | 44 m | Name carried over from the row above |
| 10002-1 | 1003 | Kaubamaja | 111 m | Bus 5 variants merged, no live block |
| 10003-1 | 1004 | Tühi peatus | 28 m | No routes, so hidden. Accented name for search |
| 10004-1 | 1005 | Hobujaama | 300 m | Outside the 150 m radius |
| 10005-1 | 1006 | Vigane | – | Bad latitude, so the row is skipped |
| 10010-1 | 1010 | Linnahall | far | Downstream stop |
| 10011-1 | 1011 | Kadriorg | far | End of the line, reached after midnight |
| 10012-1 | 1012 | Pärnu mnt depoo | far | Depot |
| 10013-1, 10014-1 | 1013–14 | Ringi, Ringi lõpp | far | Loop route |

## Routes

Times are minutes after midnight. A trip's row gives its time at each stop in order.

**Bus 5, `a-b`, Viru – Kadriorg.** SpecialDates `1,7`: group 1 days run the Sunday timetable.

| Trip | Days | Viru | Kaubamaja | Linnahall | Kadriorg |
|---|---|---|---|---|---|
| 0 | 12345 | 480 (08:00) | 482 | 487 | 492 |
| 1 | 12345 | 510 | 512 | 517 | 522 |
| 2 | 67 | 540 | 542 | 547 | 554 |
| 3 | 12345 | 900 | 902 | 907 | 914 |
| 4 | 1234567 | 1430 (23:50) | 1432 | 1437 | 1444 (00:04) |

**Bus 5, `b-a`, Kadriorg – Viru.** Every day: 600 and 660 from Kadriorg, reaching Viru's opposite platform (10001-2) at 606 and 666.

**Bus 5, `a-b1`, Viru – Linnahall.** Short variant, workdays: 495, 497, 502.

**Bus 5, `a-dp`, Viru – Pärnu mnt depoo.** Depot run, every day: 1300 at Viru, 1310 at the depot.

**Tram T1, `a-b`, Kopli – Kadriorg.** SpecialDates `2,*,1,7`: on 20812 the `*` keeps the calendar weekday, and the rest of group 1 runs Sunday.

| Trip | Days | Valid to | Viru | Kadriorg |
|---|---|---|---|---|
| 0 | 12345 | open | 470 | 474 |
| 1 | 12345 | 20005 (expired) | 485 | 489 |
| 2 | 12345 | open | 500 | 504 |
| 3 | 6 | open | 600 | 604 |
| 4 | 7 | open | 610 | 614 |

**Trolleybus 3, `a-b`, Viru – Hobujaama.** SpecialDates `1,0`: doesn't run on group 1 days. It exercises weekday folding: trips 700 on days 6 and 7, 720 on days 1234 and 5, 730 on days 1234, and 800 on days 12345 and 67. After folding: Weekends 700, Workdays 720, Mon–Thu 730, All 800.

**Bus 9, `a-a`, Viru – Ringi – Viru.** A loop, so Viru is both the first and the last stop. Trips at 600 and 660 every day, 5 minutes between stops. SpecialDates `0` clears the value carried over.

## Live feed at Viru, Wednesday 07:55

| Route | Scheduled | Expected | Countdown | Destination | Covers |
|---|---|---|---|---|---|
| T1 | 470 (07:50) | 07:58 | 180 s | Kadriorg | Late bus whose scheduled time has passed, 8 min late |
| 5 | 480 | 08:01 | 360 s | Kadriorg | 1 min late |
| 73 | 490 | 08:10 | 900 s | Pärnu mnt depoo | Route without a timetable here. Depot recognised by name. Extra data `Z` |
| T1 | 500 | 08:20 | 1500 s | Kadriorg | |
| 5 | 525 | 08:45 | 3000 s | Kadriorg | Extra run missing from the timetable |
| 73 | 520 | 08:40 | 2700 s | Kadriorg | |

There's also a block for siri 9999, which wasn't requested and must be ignored. Kaubamaja (1003) was requested but has no block.

## Planned features

The same network is meant for the planned features in
[`docs/planned-features.md`](../docs/planned-features.md). Their expected results on
this data are listed there.
