# Everything the app shows, except stop names, notices and the log's lines.
# `src/utils/language.rs` checks that each language has the same messages.

## Tabs and page titles

nearby = Nearby
favourites = Favourites
search = Search
notices = Notices
more = More
timetable = Timetable
announcements = Announcements
settings = Settings
about = About
about-description = Upcoming public transport departures from the stops around you in Tallinn.
about-disclaimer = Tasku Peatus is not an official app of the city of Tallinn. Departures can differ from the real times.
about-promise = No ads, no tracking, no account.
about-version = Version { $version }
data = Data
privacy = Privacy
source-code = Source code
about-author = Made by { $author }
about-privacy = Your location stays on your device. The app only sends transport.tallinn.ee the stops whose departures it shows.
about-privacy-updates = Your location stays on your device. The app only sends transport.tallinn.ee the stops whose departures it shows, and checks GitHub for updates.
about-data = Timetables, live departures and notices come from { $source }.
about-source = The source code is on { $source }.
about-licences = Open source licences
licences = Licences
licences-intro = Tasku Peatus is built with these open source libraries. Tap a licence to read it.
whats-new = What's new
updated-to = Updated to { $version }
updated-details = See what has changed in this version.
this-version = This version
unreleased = Unreleased
changes-in-english = The list of changes is in English.
added = Added
changed = Changed
fixed = Fixed
removed = Removed
custom-location = Custom location
logs = Logs

## Departures

no-departures = No departures
now = now
# Under the number of seconds, minutes or hours left.
seconds = { $count ->
    [one] second
   *[other] seconds
}
minutes = { $count ->
    [one] minute
   *[other] minutes
}
hours = { $count ->
    [one] hour
   *[other] hours
}
in-seconds = { $count ->
    [one] in { $count } second
   *[other] in { $count } seconds
}
in-minutes = { $count ->
    [one] in { $count } minute
   *[other] in { $count } minutes
}
in-hours = { $count ->
    [one] in { $count } hour
   *[other] in { $count } hours
}
# The trip's last stop is the user's.
ends-here = Ends here
no-trip = No timetable for this departure
trip-failed = Can't load this trip
loading = Loading…

## Nearby and favourites

location-disabled = Location is disabled
waiting-for-location = Waiting for location
location-error = Error: { $error }
timetables-failed = Can't load timetables. Check your internet connection.
no-stops-within = No stops within { $distance }
find-closest = Find closest
searching-within = Searching within { $distance }…
closest-stops = No stops within { $nearby }. Showing the closest, within { $distance }.
no-favourites = No favourites yet. Tap ☆ on a stop to add it.
favourites-missing = Your favourite stops are no longer in the timetable. Add them again through Search.

## Search

search-hint = Search by stop name or number
search-placeholder = Stop name or number
no-stops-found = No stops found

## Notices

notices-failed = Could not load the announcements.
try-again = Try again
no-notices = No announcements right now.
no-current-notices = No current announcements.
earlier-notices = Earlier
disruption = Disruption
announcement = Announcement
new-notice = New
period-from = From { $date }
period-until = Until { $date }

## Prompts

offline = You're offline
offline-details = Showing the saved timetables and announcements. Live departures come back once you're online.
offline-short = Offline · showing saved data
outdated = Timetable might be outdated
outdated-details = Couldn't check for timetable updates. Showing the saved timetable, so scheduled times may differ.
hide = Hide
later = Later
download = Download
new-data = New timetable data available
new-data-details = Download the timetables again to get it, or keep using the saved ones for now. It is added with the next timetable update.
download-again = Timetables need downloading again
download-again-details = The saved timetables can't be updated to this version of the app. Download them again to see departures.
update-available = Update available
update-details = Version { $new } is out, and you have { $current }. Download it from the release page.
view-release = View release
update-details-install = Version { $new } is out, and you have { $current }.
update = Update
update-downloading = Downloading version { $new }… { $percent }%
update-confirm = Confirm the install in Android's prompt to get version { $new }.
update-installing = Installing version { $new }… The app closes when it's done, so open it again afterwards.
install = Install
update-download-failed = Couldn't download the update. Check the connection and try again.
update-install-failed = Android couldn't install the update.
log-copied = Log copied
log-copied-details = It includes your location and nearby stops, so be careful where you share it.
ok = OK

## Settings

general = General
departures = Departures
updates = Updates
language = Language
# Follows the phone's language.
system-language = System
start-page = Start page
nearby-distance = Nearby distance
meters = { $count } m
kilometers = { $whole }{ $tenth ->
        [0] {""}
       *[other] .{ $tenth }
    } km
transport = Transport
all-transport = All
buses = Buses
trams = Trams
trolleybuses = Trolleybuses
# How live departures show when they leave. The options are examples.
live-times = Departure times
minutes-left = In 5 min
clock-time = 12:45
check-updates = Check for app updates
timetables = Timetables
downloading = Downloading…
download-failed = Couldn't download

## Developer settings

developer = Developer options
developer-mode = Developer mode
permissions = Permissions
location = Location
precise = Precise
approximate = Approximate
install-updates = Install updates
allowed = Allowed
not-allowed = Not allowed
taps-left = { $count ->
    [one] { $count } more tap for developer mode
   *[other] { $count } more taps for developer mode
}
detailed-log = Detailed log
stop-ids = Stop IDs
fixed-location = Fixed location
fixed-location-off = Off
far-from-stops = { $place } (no stops)
custom-place = Custom
latitude = Latitude
longitude = Longitude
paste-hint = Pasting both, latitude first, fills in both fields.
use-location = Use this location
saved-logs = Saved logs
this-session = This session
kilobytes = { $count } KB
log-failed = Can't read the log: { $error }
log-empty = The log is empty

## Dates

today-at = Today, { $time }
day-at = { $day } { $month }, { $time }
day-of-year = { $day } { $month } { $year }
month = { $number ->
    [1] Jan
    [2] Feb
    [3] Mar
    [4] Apr
    [5] May
    [6] Jun
    [7] Jul
    [8] Aug
    [9] Sep
    [10] Oct
    [11] Nov
   *[12] Dec
}
