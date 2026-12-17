# Todo

## Bugs

- [ ] **`parse_stops` skips the first data row** of `stops.txt`
  (`src/utils/transit/parsers/stops.rs`). In the real feed that row is an area row, but
  the skip is unconditional.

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
