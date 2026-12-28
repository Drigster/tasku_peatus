use std::{borrow::Cow, fmt::Debug, rc::Rc, time::Duration};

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
        language::tr,
        log_file::{self, Session},
        permissions::{Permission, Status},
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
    /// Names it in the log, whatever the language.
    id: &'static str,
    icon: Bytes,
    name: String,
    options: Vec<SettingOption>,
    /// Whether its options are on and off, so it is drawn as a switch.
    switch: bool,
    /// Whether more than one option can be selected. Each is a switch then, and
    /// the last one on stays on.
    many: bool,
}

#[derive(Clone)]
struct SettingOption {
    name: String,
    /// Its name in the sheet, where there is room for more.
    long_name: Option<String>,
    selected: bool,
    /// Switches to this option and saves it.
    select: Rc<dyn Fn()>,
}

impl Setting {
    /// A setting whose options are `values`, read with `get` and changed with
    /// `set`.
    fn new<T: Copy + PartialEq + Debug + 'static>(
        settings: &SettingsSlice,
        id: &'static str,
        (icon, name): (Bytes, String),
        values: &[T],
        value_name: fn(T) -> String,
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
                    long_name: None,
                    selected: value == current,
                    select: Rc::new(move || {
                        if get(&settings.peek()) == value {
                            return;
                        }
                        log::info!("Setting {id}: {value:?}");
                        change_settings(&settings, |s| set(s, value));
                    }),
                }
            })
            .collect();
        Self {
            id,
            icon,
            name,
            options,
            switch: false,
            many: false,
        }
    }

    /// A setting that is on or off.
    fn switch(
        settings: &SettingsSlice,
        id: &'static str,
        (icon, name): (Bytes, String),
        get: fn(&settings::Settings) -> bool,
        set: fn(&mut settings::Settings, bool),
    ) -> Self {
        // Neither option's name is shown.
        let options = &[true, false];
        Self {
            switch: true,
            ..Self::new(
                settings,
                id,
                (icon, name),
                options,
                |_| String::new(),
                get,
                set,
            )
        }
    }

    /// The kinds of transport the Nearby page lists.
    fn transport(settings: &SettingsSlice) -> Self {
        type Field = fn(&mut ShownTransport) -> &mut bool;
        let kinds: [(&'static str, String, Field); 3] = [
            ("buses", tr!("buses"), |shown| &mut shown.buses),
            ("trams", tr!("trams"), |shown| &mut shown.trams),
            ("trolleybuses", tr!("trolleybuses"), |shown| {
                &mut shown.trolleybuses
            }),
        ];
        let mut current = settings.read().nearby.transport;
        let options = kinds
            .into_iter()
            .map(|(id, name, field)| {
                let settings = settings.clone();
                SettingOption {
                    name,
                    long_name: None,
                    selected: *field(&mut current),
                    select: Rc::new(move || {
                        let mut shown = settings.peek().nearby.transport;
                        let on = !*field(&mut shown);
                        *field(&mut shown) = on;
                        if !(shown.buses || shown.trams || shown.trolleybuses) {
                            return;
                        }
                        log::info!("Setting {id}: {on}");
                        change_settings(&settings, |s| s.nearby.transport = shown);
                    }),
                }
            })
            .collect();
        Self {
            id: "transport",
            icon: lucide::bus(),
            name: tr!("transport"),
            options,
            switch: false,
            many: true,
        }
    }

    /// The place to pretend to be at.
    fn fixed_location(settings: &SettingsSlice) -> Self {
        let mut places = vec![None];
        places.extend(FixedPlace::KNOWN.map(Some));
        let mut setting = Self::new(
            settings,
            "fixed-location",
            (lucide::map_pinned(), tr!("fixed-location")),
            &places,
            |place| place.map_or_else(|| tr!("fixed-location-off"), FixedPlace::name),
            |s| s.fixed_place,
            |s, place| s.fixed_place = place,
        );
        for (option, place) in setting.options.iter_mut().zip(&places) {
            if *place == Some(FixedPlace::Tartu) {
                option.long_name = Some(tr!("far-from-stops", place: option.name.clone()));
            }
        }
        // Used once its coordinates are entered, also to change them.
        setting.options.push(SettingOption {
            name: FixedPlace::Custom.name(),
            long_name: None,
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
            return tr!("all-transport").into();
        }
        let selected: Vec<&str> = self
            .options
            .iter()
            .filter(|option| option.selected)
            .map(|option| option.name.as_str())
            .collect();
        selected.join(", ").into()
    }
}

/// Related settings, in a card under a title.
struct Group {
    title: String,
    settings: Vec<Setting>,
    /// Whether the [`TimetableRow`] follows them.
    timetables: bool,
    /// Whether a row for each of [`Permission::all`] follows them.
    permissions: bool,
}

impl Group {
    fn new(title: String, settings: Vec<Setting>) -> Self {
        Self {
            title,
            settings,
            timetables: false,
            permissions: false,
        }
    }
}

/// Every setting. The developer ones are there
/// only in developer mode.
fn groups(settings: &SettingsSlice) -> Vec<Group> {
    let mut groups = vec![
        Group::new(
            tr!("general"),
            vec![
                Setting::new(
                    settings,
                    "language",
                    (lucide::languages(), tr!("language")),
                    &[
                        None,
                        Some(Language::English),
                        Some(Language::Estonian),
                        Some(Language::Russian),
                    ],
                    |language| {
                        language.map_or_else(
                            || tr!("system-language"),
                            |language| language.name().into(),
                        )
                    },
                    |s| s.language,
                    |s, language| s.language = language,
                ),
                Setting::new(
                    settings,
                    "start-page",
                    (lucide::house(), tr!("start-page")),
                    &StartPage::ALL,
                    StartPage::name,
                    |s| s.start_page,
                    |s, page| s.start_page = page,
                ),
            ],
        ),
        Group::new(
            tr!("departures"),
            vec![
                Setting::new(
                    settings,
                    "nearby-distance",
                    (lucide::map_pin(), tr!("nearby-distance")),
                    &NearbyDistance::ALL,
                    NearbyDistance::name,
                    |s| s.nearby.distance,
                    |s, distance| s.nearby.distance = distance,
                ),
                Setting::transport(settings),
                Setting::new(
                    settings,
                    "live-times",
                    (lucide::clock(), tr!("live-times")),
                    &LiveTimes::ALL,
                    LiveTimes::name,
                    |s| s.live_times,
                    |s, times| s.live_times = times,
                ),
            ],
        ),
        Group {
            timetables: true,
            // Also holds the timetables, so it stays in builds that don't
            // check for app updates.
            ..Group::new(
                tr!("updates"),
                vec![
                    #[cfg(feature = "self-update")]
                    Setting::switch(
                        settings,
                        "check-updates",
                        (lucide::download(), tr!("check-updates")),
                        |s| s.check_updates,
                        |s, on| s.check_updates = on,
                    ),
                ],
            )
        },
        Group {
            permissions: true,
            ..Group::new(tr!("permissions"), Vec::new())
        },
    ];
    if settings.read().developer_mode {
        groups.push(Group::new(
            tr!("developer"),
            vec![
                Setting::switch(
                    settings,
                    "developer-mode",
                    (lucide::code(), tr!("developer-mode")),
                    |s| s.developer_mode,
                    |s, on| s.developer_mode = on,
                ),
                Setting::switch(
                    settings,
                    "detailed-log",
                    (lucide::scroll_text(), tr!("detailed-log")),
                    |s| s.log_details,
                    |s, on| s.log_details = on,
                ),
                Setting::switch(
                    settings,
                    "stop-ids",
                    (lucide::hash(), tr!("stop-ids")),
                    |s| s.stop_ids,
                    |s, on| s.stop_ids = on,
                ),
                Setting::fixed_location(settings),
            ],
        ));
    }
    groups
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
            .flat_map(|group| &group.settings)
            .find(|setting| picking.read().is_none_or(|id| id == setting.id));
        let sheet = picked.map(|setting| options_sheet(setting, sheet_open));

        let mut list = rect().width(Size::Fill).padding(8.0).spacing(8.0);
        for group in groups {
            let mut rows: Vec<Element> = group
                .settings
                .into_iter()
                .map(|setting| setting_row(setting, picking, sheet_open))
                .collect();
            if group.timetables {
                rows.push(TimetableRow.into_element());
            }
            if group.permissions {
                rows.extend(
                    Permission::all()
                        .into_iter()
                        .map(|permission| PermissionRow(permission).into_element()),
                );
            }
            // Outside Android there are no permissions to list.
            if rows.is_empty() {
                continue;
            }
            list = list.child(section_title(group.title)).child(ListCard(rows));
        }

        if settings.read().developer_mode {
            list = list
                .child(section_title(tr!("saved-logs")))
                .child(SavedLogs);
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
    if setting.switch
        && let [on, off] = setting.options.as_slice()
    {
        let is_on = on.selected;
        let select = if is_on { &off.select } else { &on.select }.clone();
        return list_toggle_row(Some(setting.icon), setting.name, is_on, move || select());
    }
    let id = setting.id;
    let current = setting.current();
    list_row(
        Some(setting.icon),
        setting.name,
        Some(current),
        Some(lucide::chevron_right()),
        move || {
            let (mut picking, mut sheet_open) = (picking, sheet_open);
            picking.set(Some(id));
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
            let name = option.long_name.as_ref().unwrap_or(&option.name).clone();
            if setting.many {
                return list_toggle_row(None, name, option.selected, move || select());
            }
            list_option_row(name, option.selected, move || {
                let mut open = open;
                select();
                open.set(false);
            })
        })
        .collect();
    BottomSheet::new(
        *open.read(),
        setting.icon.clone(),
        setting.name.clone(),
        ListCard(options),
        move |_| open.set(false),
    )
}

/// Whether a permission is allowed. Pressing it opens the screen in Android's
/// settings where the user changes it. Read again whenever the app comes back
/// to the front, as after changing it there.
#[derive(PartialEq)]
struct PermissionRow(Permission);

impl Component for PermissionRow {
    fn render(&self) -> impl IntoElement {
        let permission = self.0;
        let focused = use_hook(|| Platform::get().current_window().is_app_focused);
        let mut status = use_state(move || permission.status());
        use_side_effect(move || {
            if *focused.read() {
                status.set_if_modified(permission.status());
            }
        });

        let (icon, name) = match permission {
            Permission::Location => (lucide::map_pin(), tr!("location")),
            #[cfg(feature = "self-update")]
            Permission::InstallUpdates => (lucide::package(), tr!("install-updates")),
        };
        let value = (*status.read()).map(|status| {
            match status {
                Status::Precise => tr!("precise"),
                Status::Approximate => tr!("approximate"),
                Status::Allowed => tr!("allowed"),
                Status::NotAllowed => tr!("not-allowed"),
            }
            .into()
        });
        list_row(
            Some(icon),
            name,
            value,
            Some(lucide::chevron_right()),
            move || permission.open_settings(),
        )
    }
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
            TimetableDownload::Requested | TimetableDownload::Running => tr!("downloading").into(),
            TimetableDownload::Failed => tr!("download-failed").into(),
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
            tr!("timetables"),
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
                let name = session.as_ref().map_or(tr!("this-session"), |session| {
                    short_date_time(session.started, today)
                });
                let path = session.as_ref().map(|session| session.path.clone());
                let shown = shown.clone();
                list_row(
                    Some(lucide::scroll_text()),
                    name,
                    Some(tr!("kilobytes", count: size.div_ceil(1024)).into()),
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
            format!("{version} · {}", tr!("developer-mode"))
        } else if left <= PRESSES_LEFT_SHOWN {
            tr!("taps-left", count: left)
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
fn section_title(name: String) -> Element {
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
