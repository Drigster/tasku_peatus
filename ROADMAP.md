# Roadmap

What is planned for Tasku Peatus, release by release. Plans can change, and there are no
dates. What is already done is in the [changelog](CHANGELOG.md).

## 0.10.0: updates and About

- [ ] **Updating from the app** on Android, instead of downloading the new version by hand
- [ ] **More tab:** what's new in each version, and a way to report a problem
- [ ] **About page:** the version, where the data comes from, the source code and licences
- [ ] The app's name, version and a link to this repository in every request it sends
- [ ] **Signed with a release key** instead of the build machine's debug key. The APK carries
  a lineage that lets the installed debug-signed app update to it, so nobody has to
  reinstall.

To decide:

- Does the app update after one tap, or by itself?
- Does the version move from the settings to the About page, with the taps for developer mode?

## 0.11.0: beyond the city

- [ ] **County buses** in Harju County, including the local village lines
- [ ] **Trains**
- [ ] County buses and trains as separate choices in the transport setting
- [ ] **Symbols for night and express lines** next to the line number
- [ ] Still signed with the key lineage

County buses have no live departures, so their times are shown plainly, without the
underline that marks a time the live feed hasn't confirmed. The same goes for trains, unless
there is live data the app may use.

To find out:

- Is there open data on train delays?

## 0.12.0: tutorial

- [ ] **Interactive tutorial** with example stops and departures. It also explains why the app
  needs the location, and where the data comes from.
- [ ] After an update, only the steps for the new features
- [ ] Still signed with the key lineage, for the last time

To decide:

- Does the tutorial start the same way for people who already use the app as for new ones?

## 1.0.0: first full release

- [ ] A licence for the source code
- [ ] Signed with the release key only, without the lineage. Anyone still on a version signed
  with the debug key (0.9.x or older) has to reinstall the app to get 1.0.0.

## Not planned for a release yet

- [ ] **iOS**
- [ ] **Trips after the last stop:** many buses turn around and carry on in the other direction.
  This needs checking in the field first.
- [ ] A check of the Estonian wording by a fluent speaker
- [ ] A test of the current version on a Sailfish phone

Known bugs are in [`TODO.md`](TODO.md), and how the features work is in
[`docs/planned-features.md`](docs/planned-features.md).
