# Todo

## Bugs

- [ ] **Late buses just after midnight.** `ServiceClock::now()` (`src/components/stop.rs`)
  starts counting minutes from 0 at midnight, while the timetable and the live feed keep
  counting past 1440. A 23:50 bus still late at 00:02 can drop out of the row's five times
  while the countdown points at it. First capture the live feed around 00:00 to see what
  it sends after midnight, then turn that into a fixture, a test and a fix.
- [ ] **No HTTP timeouts.** The `ureq` calls in `src/utils/transit/cache.rs` and
  `parsers/departures.rs` have no timeout, so a stalled connection can hold up startup or
  the departures refresh indefinitely.
- [ ] **`parse_stops` skips the first data row** of `stops.txt`
  (`src/utils/transit/parsers/stops.rs`). In the real feed that row is an area row, but
  the skip is unconditional.
- [ ] **`parse_csv_line` panics on quoted fields** (`src/utils/text_utils.rs`): a field in
  quotes matches the regex's first group, and `c.get(2).unwrap()` then panics.

## Features

Decisions, open questions and expected results are in
[`docs/planned-features.md`](docs/planned-features.md). Go through each one's open
questions before building it.

- [x] **Trip view:** tap a row to see that trip's times at the following stops.
- [ ] **Trip view after the terminus:** many buses continue in the opposite direction
  instead of going to the depot. Needs testing in the field; most likely needs a
  hardcoded list of stops where buses continue. See `docs/planned-features.md`.
- [x] **Favourites.** Star a stop; the Favourites tab in the bottom bar shows them.
- [x] **Stop search.** A Search tab finds any served stop by name, stop id or SIRI id.

## Checks

- [ ] Deploy the SQLite build to the Sailfish phone and check it there. It cross-compiles,
  but hasn't run on the device.
