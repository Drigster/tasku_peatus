# Changelog

All notable changes to Tasku Peatus. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- **About page:** in the More tab, with where the app's data comes from, what it sends where,
  a link to its source code, the licences of the libraries it is built with, who made it and
  its version. The version, and the seven taps on it that switch developer mode on, moved
  here from the bottom of the settings.
- **Updating from the app:** on Android, the update prompt's Update button downloads the new
  version, showing how far it has got, and Android then asks to install it. The first time,
  Android asks to allow installs from Tasku Peatus. The prompt says when the install has
  started, and that the app closes once it's done. Elsewhere the button still opens the
  release page.
- **Permissions in the settings:** on Android, whether the app may use the location, precisely
  or only roughly, and install updates. Tapping one opens the place in Android's settings
  where it is changed.
- **Build without self-updating:** the `self-update` feature, on by default, can be left out
  for a build that neither checks for nor installs updates. On Android it is the
  `noSelfUpdate` flavor.

### Changed

- **Requests say who sends them:** every request to transport.tallinn.ee and GitHub names the
  app, its version and this repository, as in
  `TaskuPeatus/0.10.0 (+https://github.com/Drigster/tasku_peatus)`. The timetable and departure
  requests used to send only the name of the HTTP library.

## [0.9.0] - 2026-12-17

### Added

- **Outdated timetable warning:** a card like the offline one says when the app couldn't
  check for a newer timetable. Only one of the two shows at a time.
- **Estonian and Russian:** the app follows the phone's language, or the one chosen in the
  settings. Stop names and announcements stay as the city publishes them.
- **More tab:** holds the settings. The app's version is after the settings.
- **Developer mode:** tap the version seven times to switch it on. It shows the logs in the
  More tab, and adds settings for a more detailed log, showing stop ids and pretending to be
  somewhere else, and a list of the logs kept from the last few sessions.
- **Find closest:** when no stop is nearby, the Nearby page says so instead of showing a
  spinner, and a button looks further, up to 5 km, until it finds one.
- **Settings:** the page the app starts on, how far to look for nearby stops (150, 300 or
  500 m), whether nearby stops show buses, trams and trolleybuses, minutes left or clock time
  for live departures, and whether to check for app updates. It also shows when the
  timetables were downloaded, and tapping that downloads them again.
- **Android's back button:** closes an open sheet or popup, goes back from a page, then to
  the start page, then leaves the app. It did nothing before.
- **Copy the log:** a button on the Logs page copies the log to the clipboard,
  and reminds you that it includes your location.

### Changed

- **Logs moved to the More tab,** from the button in the top bar, and show only in developer
  mode.
- **The prompt to download the timetables again floats over the page** like the others, and
  prompts shown together no longer cover each other.
- **Checks for a newer timetable when you return to the app,** not only when it starts.
- **Refreshes the live departures when you return to the app,** instead of waiting for the
  next regular refresh.

### Fixed

- **Outdated timetables:** the app could keep an old timetable after a new one came out,
  showing two times a few minutes apart for the same departure. It now compares the date of
  its copy with the server's. Saved timetables are downloaded once more after updating.
- **Stuck live departures:** a request that never got an answer could stop the live
  departures from refreshing. It now gives up after 20 seconds.
- **Stuck on the spinner at startup:** a timetable server that never answered could hold up the
  start for good. The app now uses the saved timetables after 10 seconds.
- **"Can't load timetables" on the first start:** the app could show this for about 10 seconds
  before loading them, because its two downloads got in each other's way.
- **Quotes in the city's data:** a field in quotes would have crashed the app.
- **Clearing the search on a computer:** clicking the x in the search box did nothing.

## [0.8.1] - 2026-12-07

### Changed

- **New app icon:** a digital departure board peeking out of a pocket. It is used on
  Android and as the desktop window icon.

## [0.8.0] - 2026-12-07

### Added

- **Notices tab:** announcements and disruptions from transport.tallinn.ee. Tap a card to
  read the full text; links in it open in the browser.
- **Disruptions stand out:** current disruptions are shown in red at the top of the list.
  While one is on, the Notices tab's bell turns into a red warning triangle, and departure
  rows of the routes it names get a warning after their destination.
- **Unread count:** the Notices tab shows how many notices you haven't seen. Opening the tab
  marks them read, and the ones that were new get a **New** tag.
- **Notices offline:** notices are saved and shown when there's no connection. Ones the site
  stops listing stay under **Earlier** for at least a week.
- **Offline prompt:** a card above the bottom bar says when the app is offline. **Hide**
  shrinks it to one line; tap the line to see the card again.

### Changed

- The timetable database is migrated to a new version on first start. Timetables are kept,
  and nothing is downloaded again.

## [0.7.1] - 2026-12-04

### Added

- **Update checker:** at startup the app checks GitHub for a newer release. When one exists,
  a prompt above the bottom bar links to its release page. **Later** hides it until the
  next launch.

## [0.7.0] - 2026-12-04

### Added

- **Stop sisters:** a stop across the road that serves the opposite direction is shown
  with its stop, so you can catch a bus going the other way. A lone nearby stop shows its
  sister too.
- **Database migrations:** when a new version changes the timetable database, it is
  migrated in place. If that isn't possible, or data is missing, the app asks before it
  rebuilds the data, and you can download it now or later.
- **Screenshots and a user guide** in the README.

### Changed

- **Depot-only lines** appear one hour before they leave, not all day. Lines that also run
  normal trips keep their depot runs. Search no longer lists depot-only lines as route badges.

### Fixed

- **Android:** the Cargo version is read robustly when building.
- **After midnight:** departure rows are tidied around midnight.

## [0.6.0] - 2026-12-04

### Added

- **Stop search:** a Search tab finds any stop that a route serves by name, stop id or
  SIRI id as you type, case- and accent-insensitive and forgiving typos. Each result shows
  the routes that stop there. Tapping one shows its departures, which load only then.
- **Favourites:** star a stop to save it. A Favourites tab in a new bottom bar shows the
  saved stops with live departures wherever you are, nearest first. They're kept in the
  app's data directory, so clearing the cache doesn't lose them.
- **Trip view:** tap a departure to see its trip in a drawer under the row: the stops before
  yours greyed out, your stop highlighted, and clock times for the stops after it, with
  lateness shown as `+N`.
- **Logs page:** a button in the top bar opens the current session's log. The last 5
  sessions are kept in the cache directory.
- **Holiday timetables:** holidays now use their own timetables.
- **Loading indicator:** a spinner and the location state while the timetables load.
- **Sailfish OS support:** location through GeoClue 1, with cross-build and deploy scripts.
  Location shows as disabled when it is switched off, and the first position arrives
  quickly from the location providers' cached fix.
- **`scaled` feature:** a fixed scale factor for phone displays without proper scaling.
- **Card shadows.**

### Changed

- **Timetables are stored in a SQLite database** that keeps whole trips. Stops and routes
  are downloaded again only when the server has a newer copy. Phone startup is slightly
  faster.
- **Nearby stops show up as soon as the timetables are ready.**
- **Departure rows show scheduled times from the timetable** together with live times.
- **Stops that no route serves are hidden.**
- **Android:**
  - release builds are arm64-v8a only and shrunk with R8;
  - Android API calls go through Kotlin helpers;
  - the Gradle project moved to `android/`, with build and deploy scripts.
- Updated to the latest Freya, zbus 6 and jni 0.22.

### Fixed

- **No internet connection:** the app no longer crashes, and uses the timetables it has.
- **Countdown:** it comes from the soonest live arrival.
- **Late departures:** delayed trams and buses are shown correctly.
- **After midnight:** the night before's last trams and buses show until they've left,
  with their trips, instead of every row jumping to the morning's first departure.
- **Android location:**
  - location works again;
  - location updates start when location is switched on after launch.
- **Stops and routes:** they update from the server.
- **Startup trip loading:** at startup, every row no longer loads its trip and animates its
  drawer shut.
- **Shadows:** card shadows no longer draw over other cards.
- **Location update crash:** the app no longer crashes when the location updates.

## [0.5.0] - 2026-04-06

- Upcoming departures from the stops around you in Tallinn, on desktop and Android.
