# <img src="src/assets/logo.svg" width="48" align="absmiddle" alt=""> Tasku Peatus

Upcoming public transport departures from the stops around you in Tallinn, built with
[Freya](https://freyaui.dev). Runs on desktop Linux, Android and Sailfish OS.

<table align="center">
  <tr>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/nearby.png" width="200" alt="Nearby stops and their next departures"><br>
      <sub><b>Nearby</b><br>Live departures from the stops around you</sub>
    </td>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/trip.png" width="200" alt="The stops of a trip, with how late the bus is"><br>
      <sub><b>Trip</b><br>When it reaches the next stops, and how late it is</sub>
    </td>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/favourites.png" width="200" alt="Favourite stops"><br>
      <sub><b>Favourites</b><br>The stops you starred</sub>
    </td>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/search.png" width="200" alt="Searching for a stop"><br>
      <sub><b>Search</b><br>Find any stop by name or number</sub>
    </td>
  </tr>
</table>

**[Download the latest release](https://github.com/Drigster/tasku_peatus/releases)**

*Real departures in central Tallinn on a December afternoon. More pictures are in the
[gallery](#gallery).*

## Using the app

The app opens on **Nearby**. It lists the stops within 150 m of where you are, nearest first.
You can widen that to 300 or 500 m in the settings. Each stop shows its routes, with the next
departure times and a countdown in minutes.

- **Route badges** show the line number. Trams are orange and buses are green. Trams and
  buses have their own icons.
- **Countdown** comes from the live feed, so it is the most accurate time. The times under the
  destination are the next departures.
- **Underlined times** come only from the timetable. The live feed has not confirmed them,
  so they may move or not run.
- **Tap a departure** to see when it reaches the stops after yours.
- **Lines that only go to the depot** appear one hour before they leave, not all day.
- **No stops nearby?** Tap **Find closest**. The app searches a wider area, up to 5 km,
  and shows the nearest stops it finds. It also tells you how far away they are.
- **Star** a stop to keep it in **Favourites**. Favourites are kept on your device.
- **Search** finds stops by name or number.
- **Notices** has the city's announcements and disruptions.
- **Pairs of stops:** when a stop has a stop across the road that serves the opposite
  direction, the app shows it too, so you can catch a bus going the other way.
- **Timetable data** is downloaded once and kept on your device. The app checks for a
  newer copy when it starts and when you return to it. If there is no internet, it uses the
  copy it already has. When a new version of the app needs the data rebuilt, it asks you first, and you can
  choose to download it now or later.
- **Languages:** English, Estonian and Russian. The app follows your phone's language, or the
  one you choose in the settings.
- **Settings** are in the **More** tab: the page the app starts on, the kinds of transport
  shown, whether departures show the minutes left or the time, and more.
- **Logs** show what the app has been doing, which helps when reporting a problem. They are
  in the **More** tab in developer mode: tap the version in Settings seven times.

## How it works

1. **Timetables.** `stops.txt` and `routes.txt` from
   [transport.tallinn.ee](https://transport.tallinn.ee/data/) are imported into a SQLite
   database (`timetables.sqlite` in the cache directory) that keeps whole trips. Each start
   asks the server whether its copy is newer and downloads it again only then. Offline,
   the database is used as it is.
2. **Location.** A platform backend reports whether location is available and each new
   fix. Stops within 150 m (or the distance set in Settings) that at least one route serves
   are shown, nearest first.
3. **Departures.** Each stop shows one row per route, combining the timetable with live
   times from the SIRI departures feed, which is polled about once a minute.

## Platforms

| Platform | Location | How to build |
|---|---|---|
| Desktop | Fixed position in central Tallinn | `cargo run` |
| Android | `LocationManager`, through Kotlin helpers | [`android/`](android/README.md) |
| Sailfish OS | GeoClue 1 | [`sailfish/`](sailfish/README.md) |

The `geoclue` feature also works on desktop Linux, but only where GeoClue 1 runs on the
session bus. Most distributions ship GeoClue 2 instead.

## Development

```sh
cargo run                            # desktop, with the fixed position
RUST_LOG=tasku_peatus=debug cargo run
cargo clippy --all-targets           # add --features geoclue to check that backend too
cargo test
cargo fmt
```

`CHANGELOG.md` is built into the app and shown on its What's new page, so keep to its
format: a `## [version] - date` heading per release, `###` groups such as Added, and `-`
items, which may continue on indented lines or nest one level. Only `**bold**`,
`` `code` `` and `[links](url)` are understood.

The licences page shows `src/assets/licences.json`. Regenerate it with
`scripts/licences.sh` before a release or after changing dependencies; it needs
[cargo-about](https://github.com/EmbarkStudios/cargo-about)
(`cargo install --locked --features cli cargo-about`). The licences it accepts are listed
in `about.toml`, and a dependency under any other licence makes it fail.

`src/bench.rs` benchmarks the timetable data layer on a snapshot of the real feeds; see
the top of that file for how to run it, and [`docs/benchmarks/`](docs/benchmarks/) for
results.

Logging goes through the `log` crate: `env_logger` on desktop and Sailfish (set
`RUST_LOG`), logcat under the `tasku_peatus` tag on Android. The app's own records
from info up, and warnings and errors from its dependencies, also go to a log file per
session in `logs/` in the cache directory; the last 5 sessions are kept. The logs page
(in the More tab, in developer mode) shows the current session's file or an earlier one's.

Favourite stops are kept in `favourites.txt` in the app's data directory
(`~/.local/share/tasku_peatus/` on Linux, the app's files directory on Android), one stop
id per line. What is chosen on the settings page is kept in `settings.json` next to it.

### Features

| Feature | Effect |
|---|---|
| `geoclue` | Location from GeoClue 1 instead of the fixed position |
| `scaled` | Fixed 2.375 scale factor, for phone displays without proper scaling |
| `devtools` | Freya's developer tools |
| `self-update` | On by default. Checks GitHub for a newer release at startup; on Android, downloads and installs it. Build with `--no-default-features` to leave it out |

## Layout

| Path | Contents |
|---|---|
| `src/location/` | `LocationBackend` trait and the Android, GeoClue and desktop backends |
| `src/utils/transit/` | Feed parsers, the timetable database (`db.rs`) and its refresh from the server (`cache.rs`) |
| `src/hooks/` | Hooks that connect location, stops and departures to app state |
| `src/components/`, `src/pages/`, `src/layouts/` | UI |
| `android/` | Gradle project, Kotlin helpers, build and deploy scripts |
| `sailfish/` | Cross-compilation sysroot, build and deploy scripts |
| `scripts/` | `licences.sh`, which regenerates the licences page's data |
| `testdata/` | Small transit network in the real feed formats, used by the unit tests |
| `docs/planned-features.md` | Decisions, open questions and expected results for planned features |
| `docs/benchmarks/` | Benchmark results for data layer changes |

## Gallery

<table align="center">
  <tr>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/notices.png" width="200" alt="Announcements and disruptions"><br>
      <sub><b>Notices</b><br>Announcements and disruptions from the city</sub>
    </td>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/find-closest.png" width="200" alt="The closest stops when none are nearby"><br>
      <sub><b>Find closest</b><br>The nearest stops when none are close by</sub>
    </td>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/settings.png" width="200" alt="Settings"><br>
      <sub><b>Settings</b><br>Language, distance, transport and more</sub>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/nearby-et.png" width="200" alt="Nearby stops in Estonian"><br>
      <sub><b>Eesti keeles</b><br>The app in Estonian</sub>
    </td>
    <td align="center" valign="top" width="220">
      <img src="docs/screenshots/nearby-ru.png" width="200" alt="Nearby stops in Russian"><br>
      <sub><b>По-русски</b><br>The app in Russian</sub>
    </td>
  </tr>
</table>
