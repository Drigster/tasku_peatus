use std::{borrow::Cow, rc::Rc, time::Duration};

use chrono::{DateTime, Local, Utc};
use freya::{
    icons::lucide,
    prelude::*,
    radio::{RadioSliceMut, use_radio},
    router::RouterContext,
};

use crate::{
    app::Route,
    components::{BottomSheet, ListCard, list_option_row, list_row, list_toggle_row},
    launch_config::{Data, DataChannel, TimetableDownload},
    pages::open_log,
    utils::{
        log_file::{self, Session},
        settings::{
            self, FixedPlace, Language, LiveTimes, NearbyDistance, ShownTransport, StartPage,
        },
        text_utils::short_date_time,
        transit::db,
    },
};

type SettingsSlice = RadioSliceMut<Data, settings::Settings, DataChannel>;

/// Changes the settings, puts them into effect and saves them.
pub(crate) fn change_settings(
    settings: &SettingsSlice,
    change: impl FnOnce(&mut settings::Settings),
) {
    let mut settings = settings.clone();
    let mut updated = settings.peek().clone();
    change(&mut updated);
    log_file::set_detailed(updated.detailed_log());
    settings.set(updated.clone());
    blocking::unblock(move || {
        if let Err(e) = settings::save(&updated) {
            log::error!("Could not save the settings: {e}");
        }
    })
    .detach();
}

/// One setting, ready to draw: its name, and its options in order.
#[derive(Clone)]
struct Setting {
    icon: Bytes,
    name: &'static str,
    options: Vec<SettingOption>,
    /// Whether more than one option can be selected. Each is a switch then, and
    /// the last one on stays on.
    many: bool,
}

#[derive(Clone)]
struct SettingOption {
    name: &'static str,
    selected: bool,
    /// Switches to this option and saves it.
    select: Rc<dyn Fn()>,
}

impl Setting {
    /// A setting whose options are `values`, read with `get` and changed with
    /// `set`.
    fn new<T: Copy + PartialEq + 'static>(
        settings: &SettingsSlice,
        icon: Bytes,
        name: &'static str,
        values: &[T],
        value_name: fn(T) -> &'static str,
        get: fn(&settings::Settings) -> T,
        set: fn(&mut settings::Settings, T),
    ) -> Self {
        let current = get(&settings.read());
        let options = values
            .iter()
            .map(|&value| {
                let settings = settings.clone();
                SettingOption {
                    name: value_name(value),
                    selected: value == current,
                    select: Rc::new(move || {
                        if get(&settings.peek()) == value {
                            return;
                        }
                        log::info!("{name} set to {}", value_name(value));
                        change_settings(&settings, |s| set(s, value));
                    }),
                }
            })
            .collect();
        Self {
            icon,
            name,
            options,
            many: false,
        }
    }

    /// The kinds of transport the Nearby page lists.
    fn transport(settings: &SettingsSlice) -> Self {
        type Field = fn(&mut ShownTransport) -> &mut bool;
        let kinds: [(&'static str, Field); 3] = [
            ("Buses", |shown| &mut shown.buses),
            ("Trams", |shown| &mut shown.trams),
            ("Trolleybuses", |shown| &mut shown.trolleybuses),
        ];
        let mut current = settings.read().nearby.transport;
        let options = kinds
            .into_iter()
            .map(|(name, field)| {
                let settings = settings.clone();
                SettingOption {
                    name,
                    selected: *field(&mut current),
                    select: Rc::new(move || {
                        let mut shown = settings.peek().nearby.transport;
                        let on = !*field(&mut shown);
                        *field(&mut shown) = on;
                        if !(shown.buses || shown.trams || shown.trolleybuses) {
                            return;
                        }
                        log::info!("{name} nearby: {}", on_off(on));
                        change_settings(&settings, |s| s.nearby.transport = shown);
                    }),
                }
            })
            .collect();
        Self {
            icon: lucide::bus(),
            name: "Transport",
            options,
            many: true,
        }
    }

    /// The place to pretend to be at.
    fn fixed_location(settings: &SettingsSlice) -> Self {
        let mut places = vec![None];
        places.extend(FixedPlace::KNOWN.map(Some));
        let mut setting = Self::new(
            settings,
            lucide::map_pinned(),
            "Fixed location",
            &places,
            |place| place.map_or("Off", FixedPlace::name),
            |s| s.fixed_place,
            |s, place| s.fixed_place = place,
        );
        // Used once its coordinates are entered, also to change them.
        setting.options.push(SettingOption {
            name: FixedPlace::Custom.name(),
            selected: settings.read().fixed_place == Some(FixedPlace::Custom),
            select: Rc::new(|| {
                RouterContext::get().push(Route::CustomLocation);
            }),
        });
        setting
    }

    /// The selected option, or options.
    fn current(&self) -> Cow<'static, str> {
        if self.many && self.options.iter().all(|option| option.selected) {
            return "All".into();
        }
        let selected: Vec<&str> = self
            .options
            .iter()
            .filter(|option| option.selected)
            .map(|option| option.name)
            .collect();
        selected.join(", ").into()
    }
}

/// The group that also has the [`TimetableRow`].
const UPDATES: &str = "Updates";

/// Every setting, under the title of its group. The developer ones are there
/// only in developer mode.
fn groups(settings: &SettingsSlice) -> Vec<(&'static str, Vec<Setting>)> {
    let mut groups = vec![
        (
            "General",
            vec![
                Setting::new(
                    settings,
                    lucide::languages(),
                    "Language",
                    &[
                        None,
                        Some(Language::English),
                        Some(Language::Estonian),
                        Some(Language::Russian),
                    ],
                    |language| language.map_or("System", Language::name),
                    |s| s.language,
                    |s, language| s.language = language,
                ),
                Setting::new(
                    settings,
                    lucide::house(),
                    "Start page",
                    &StartPage::ALL,
                    StartPage::name,
                    |s| s.start_page,
                    |s, page| s.start_page = page,
                ),
            ],
        ),
        (
            "Departures",
            vec![
                Setting::new(
                    settings,
                    lucide::map_pin(),
                    "Nearby distance",
                    &NearbyDistance::ALL,
                    NearbyDistance::name,
                    |s| s.nearby.distance,
                    |s, distance| s.nearby.distance = distance,
                ),
                Setting::transport(settings),
                Setting::new(
                    settings,
                    lucide::clock(),
                    "Live times",
                    &LiveTimes::ALL,
                    LiveTimes::name,
                    |s| s.live_times,
                    |s, times| s.live_times = times,
                ),
            ],
        ),
        (
            UPDATES,
            vec![Setting::new(
                settings,
                lucide::download(),
                "Check for app updates",
                &[true, false],
                on_off,
                |s| s.check_updates,
                |s, check| s.check_updates = check,
            )],
        ),
    ];
    if settings.read().developer_mode {
        groups.push((
            "Developer",
            vec![
                Setting::new(
                    settings,
                    lucide::code(),
                    "Developer mode",
                    &[true, false],
                    on_off,
                    |s| s.developer_mode,
                    |s, on| s.developer_mode = on,
                ),
                Setting::new(
                    settings,
                    lucide::scroll_text(),
                    "Detailed log",
                    &[true, false],
                    on_off,
                    |s| s.log_details,
                    |s, on| s.log_details = on,
                ),
                Setting::new(
                    settings,
                    lucide::hash(),
                    "Stop IDs",
                    &[true, false],
                    on_off,
                    |s| s.stop_ids,
                    |s, on| s.stop_ids = on,
                ),
                Setting::fixed_location(settings),
            ],
        ));
    }
    groups
}

/// The option names of a setting drawn as a switch.
fn on_off(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

/// What the user can change about the app. Each choice is saved right away.
#[derive(PartialEq)]
pub struct Settings;

impl Component for Settings {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::SettingsUpdate);
        let settings = radio.slice_mut(DataChannel::SettingsUpdate, |s| &mut s.settings);
        // The setting last opened, kept while its sheet slides away.
        let picking = use_state(|| None::<&'static str>);
        let sheet_open = use_state(|| false);
        let mut page_height = use_state(|| 0.0_f32);
        let mut list_height = use_state(|| 0.0_f32);
        // Keeps the version at the bottom of the page, or after the last card
        // once they don't all fit.
        let gap = (*page_height.read() - *list_height.read() - VERSION_HEIGHT).max(0.0);

        use_hook(|| log::info!("Opened the settings page"));

        let groups = groups(&settings);
        // There is always a sheet, so the first one opened slides in too.
        let picked = groups
            .iter()
            .flat_map(|(_, settings)| settings)
            .find(|setting| picking.read().is_none_or(|name| name == setting.name));
        let sheet = picked.map(|setting| options_sheet(setting, sheet_open));

        let mut list = rect().width(Size::Fill).padding(8.0).spacing(8.0);
        for (title, settings) in groups {
            let mut rows: Vec<Element> = settings
                .into_iter()
                .map(|setting| setting_row(setting, picking, sheet_open))
                .collect();
            if title == UPDATES {
                rows.push(TimetableRow.into_element());
            }
            list = list.child(section_title(title)).child(ListCard(rows));
        }

        if settings.read().developer_mode {
            list = list.child(section_title("Saved logs")).child(SavedLogs);
        }

        rect()
            .expanded()
            .on_sized(move |e: Event<SizedEventData>| {
                page_height.set_if_modified(e.area.height());
            })
            .child(
                ScrollView::new()
                    .child(list.on_sized(move |e: Event<SizedEventData>| {
                        list_height.set_if_modified(e.area.height());
                    }))
                    .child(rect().height(Size::px(gap)))
                    .child(Version),
            )
            .maybe_child(sheet)
    }
}

/// A setting's row. A setting that is only on or off is a switch; the others
/// show their current option and open a sheet with all of them.
fn setting_row(
    setting: Setting,
    picking: State<Option<&'static str>>,
    sheet_open: State<bool>,
) -> Element {
    if let [on, off] = setting.options.as_slice()
        && on.name == on_off(true)
    {
        let is_on = on.selected;
        let select = if is_on { &off.select } else { &on.select }.clone();
        return list_toggle_row(Some(setting.icon), setting.name, is_on, move || select());
    }
    let name = setting.name;
    let current = setting.current();
    list_row(
        Some(setting.icon),
        name,
        Some(current),
        Some(lucide::chevron_right()),
        move || {
            let (mut picking, mut sheet_open) = (picking, sheet_open);
            picking.set(Some(name));
            sheet_open.set(true);
        },
    )
}

/// The sheet with the options of the setting being changed. Picking one closes
/// it, unless more than one can be picked.
fn options_sheet(setting: &Setting, mut open: State<bool>) -> BottomSheet {
    let options = setting
        .options
        .iter()
        .map(|option| {
            let select = option.select.clone();
            if setting.many {
                return list_toggle_row(None, option.name, option.selected, move || select());
            }
            list_option_row(option.name, option.selected, move || {
                let mut open = open;
                select();
                open.set(false);
            })
        })
        .collect();
    BottomSheet::new(
        *open.read(),
        setting.icon.clone(),
        setting.name,
        ListCard(options),
        move |_| open.set(false),
    )
}

/// When the timetables were last downloaded. Pressing it downloads them again,
/// for when the times look wrong.
#[derive(PartialEq)]
struct TimetableRow;

impl Component for TimetableRow {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::TimetableDownloadUpdate);
        let download = radio.slice_mut(DataChannel::TimetableDownloadUpdate, |s| {
            &mut s.timetable_download
        });
        let ready = radio.slice(DataChannel::StopsUpdate, |s| {
            &s.transit_data.timetable_ready
        });
        let mut downloaded_at = use_state(|| None::<DateTime<Utc>>);

        use_hook({
            let mut download = download.clone();
            move || {
                if *download.peek() == TimetableDownload::Failed {
                    download.set(TimetableDownload::Idle);
                }
            }
        });
        use_side_effect({
            let download = download.clone();
            move || {
                // Read again after a download, and after the one at startup.
                let _ = (*download.read(), *ready.read());
                spawn(async move {
                    let read = blocking::unblock(|| {
                        let conn = db::open_reader(&db::path())?;
                        db::cached_at(&conn, db::Feed::Routes)
                    })
                    .await;
                    downloaded_at.set_if_modified(read.ok().flatten());
                });
            }
        });

        let value = match *download.read() {
            TimetableDownload::Requested | TimetableDownload::Running => "Downloading…".into(),
            TimetableDownload::Failed => "Couldn't download".into(),
            TimetableDownload::Idle => match *downloaded_at.read() {
                Some(at) => short_date_time(
                    at.with_timezone(&Local).naive_local(),
                    Local::now().date_naive(),
                )
                .into(),
                None => "".into(),
            },
        };
        list_row(
            Some(lucide::calendar_clock()),
            "Timetables",
            Some(value),
            Some(lucide::refresh_cw()),
            move || {
                let mut download = download.clone();
                let idle = matches!(
                    *download.peek(),
                    TimetableDownload::Idle | TimetableDownload::Failed
                );
                if idle {
                    log::info!("Downloading the timetables again, as asked");
                    download.set(TimetableDownload::Requested);
                }
            },
        )
    }
}

/// The logs kept, newest first, with their sizes. Pressing one opens it on the
/// logs page.
#[derive(PartialEq)]
struct SavedLogs;

impl Component for SavedLogs {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::ShownLogUpdate);
        let shown = radio.slice_mut(DataChannel::ShownLogUpdate, |s| &mut s.shown_log);
        let mut sessions = use_state(Vec::<(Option<Session>, u64)>::new);

        use_hook(move || {
            spawn(async move {
                sessions.set(
                    blocking::unblock(|| {
                        let earlier = log_file::earlier_sessions().into_iter().map(Some);
                        std::iter::once(None)
                            .chain(earlier)
                            .map(|session| {
                                let path = session.as_ref().map(|session| session.path.as_path());
                                let size = log_file::size(path);
                                (session, size)
                            })
                            .collect()
                    })
                    .await,
                );
            });
        });

        let today = Local::now().date_naive();
        let rows = sessions
            .read()
            .iter()
            .map(|(session, size)| {
                let name = session.as_ref().map_or("This session".into(), |session| {
                    short_date_time(session.started, today)
                });
                let path = session.as_ref().map(|session| session.path.clone());
                let shown = shown.clone();
                list_row(
                    Some(lucide::scroll_text()),
                    name,
                    Some(format!("{} KB", size.div_ceil(1024)).into()),
                    Some(lucide::chevron_right()),
                    move || open_log(&shown, path.clone()),
                )
            })
            .collect();
        ListCard(rows)
    }
}

/// How much room the version takes.
const VERSION_HEIGHT: f32 = 44.0;

/// How many quick presses on the version switch developer mode on.
const DEVELOPER_PRESSES: u32 = 7;

/// From how many presses left on the version says so, so that a stray press or
/// two changes nothing on the page.
const PRESSES_LEFT_SHOWN: u32 = 3;

/// How long after the last press the count starts over.
const PRESS_PAUSE: Duration = Duration::from_millis(1500);

/// The app's version, faint, after all the settings. Pressing it repeatedly
/// switches developer mode on.
#[derive(PartialEq)]
struct Version;

impl Component for Version {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::SettingsUpdate);
        let settings = radio.slice_mut(DataChannel::SettingsUpdate, |s| &mut s.settings);
        let mut presses = use_state(|| 0_u32);

        let version = concat!("Tasku Peatus ", env!("CARGO_PKG_VERSION"));
        let developer_mode = settings.read().developer_mode;
        let left = DEVELOPER_PRESSES.saturating_sub(*presses.read());
        let text = if developer_mode {
            format!("{version} · Developer mode")
        } else if left == 1 {
            "1 more tap for developer mode".to_string()
        } else if left <= PRESSES_LEFT_SHOWN {
            format!("{left} more taps for developer mode")
        } else {
            version.to_string()
        };

        rect()
            .width(Size::Fill)
            .height(Size::px(VERSION_HEIGHT))
            .center()
            .on_press(move |_| {
                if settings.peek().developer_mode {
                    return;
                }
                let count = *presses.peek() + 1;
                if count >= DEVELOPER_PRESSES {
                    presses.set(0);
                    log::info!("Developer mode switched on");
                    change_settings(&settings, |s| s.developer_mode = true);
                    return;
                }
                presses.set(count);
                spawn(async move {
                    smol::Timer::after(PRESS_PAUSE).await;
                    if *presses.peek() == count {
                        presses.set(0);
                    }
                });
            })
            .child(
                label()
                    .font_size(13.0)
                    .color(Color::WHITE.with_a(170))
                    .text(text),
            )
    }
}

/// The name above a card of related settings.
fn section_title(name: &'static str) -> Element {
    rect()
        .padding((4.0, 6.0, 0.0, 6.0))
        .child(
            label()
                .font_size(14.0)
                .font_weight(FontWeight::MEDIUM)
                .color(Color::WHITE)
                .text(name),
        )
        .into_element()
}
