//! What the user chose on the settings page.
//!
//! Kept in the data directory like the favourites, so clearing the cache
//! doesn't reset it.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::utils::{language::tr, preferences::app_data_dir, transit::parsers::routes::RouteType};

/// Missing fields get their defaults, so files from older versions load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` follows the system's language.
    pub language: Option<Language>,
    pub start_page: StartPage,
    pub nearby: NearbyFilter,
    pub live_times: LiveTimes,
    /// Whether to ask GitHub for a newer version when the app starts.
    pub check_updates: bool,
    /// Whether the settings for development show. Switched on by pressing the
    /// version repeatedly.
    pub developer_mode: bool,
    /// See [`Settings::detailed_log`].
    pub log_details: bool,
    /// See [`Settings::fixed_location`].
    pub fixed_place: Option<FixedPlace>,
    /// The `(lat, lon)` of [`FixedPlace::Custom`], kept while another is used.
    pub custom_location: Option<(f64, f64)>,
    /// See [`Settings::shows_stop_ids`].
    pub stop_ids: bool,
    /// The version whose changes were last pointed out, or that was first
    /// started. `None` until then, and in files from before 0.10.0.
    pub seen_version: Option<String>,
}

impl Settings {
    /// Whether the log file keeps the app's debug records. Only in developer
    /// mode, where it can be switched off.
    pub fn detailed_log(&self) -> bool {
        self.developer_mode && self.log_details
    }

    /// The `(lat, lon)` to use instead of the phone's location. Only in
    /// developer mode.
    pub fn fixed_location(&self) -> Option<(f64, f64)> {
        match self.fixed_place.filter(|_| self.developer_mode)? {
            FixedPlace::Custom => self.custom_location,
            FixedPlace::Viru => Some((59.43655, 24.75305)),
            FixedPlace::BaltiJaam => Some((59.4403, 24.7370)),
            FixedPlace::Ulemiste => Some((59.42080, 24.79947)),
            FixedPlace::VaikeOismae => Some((59.41250, 24.63880)),
            FixedPlace::Nomme => Some((59.38790, 24.68360)),
            FixedPlace::Tartu => Some((58.37800, 26.72900)),
        }
    }

    /// Whether stops show their stop id and SIRI id. Only in developer mode.
    pub fn shows_stop_ids(&self) -> bool {
        self.developer_mode && self.stop_ids
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            start_page: StartPage::default(),
            nearby: NearbyFilter::default(),
            live_times: LiveTimes::default(),
            check_updates: true,
            developer_mode: false,
            log_details: false,
            fixed_place: None,
            custom_location: None,
            stop_ids: false,
            seen_version: None,
        }
    }
}

/// The tab the app opens on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartPage {
    #[default]
    Nearby,
    Favourites,
    Search,
}

impl StartPage {
    pub const ALL: [Self; 3] = [Self::Nearby, Self::Favourites, Self::Search];

    pub fn name(self) -> String {
        match self {
            Self::Nearby => tr!("nearby"),
            Self::Favourites => tr!("favourites"),
            Self::Search => tr!("search"),
        }
    }
}

/// Which stops and routes the Nearby page lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NearbyFilter {
    pub distance: NearbyDistance,
    pub transport: ShownTransport,
}

/// The kinds of transport the Nearby page lists. The settings page keeps at
/// least one.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShownTransport {
    /// Also anything that is neither a tram nor a trolleybus.
    pub buses: bool,
    pub trams: bool,
    pub trolleybuses: bool,
}

impl Default for ShownTransport {
    fn default() -> Self {
        Self {
            buses: true,
            trams: true,
            trolleybuses: true,
        }
    }
}

impl ShownTransport {
    pub fn shows(self, route: &RouteType) -> bool {
        match route {
            RouteType::Tram(_) => self.trams,
            RouteType::Trol(_) => self.trolleybuses,
            _ => self.buses,
        }
    }
}

/// A place to pretend to be at, to try the app out there.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedPlace {
    Viru,
    BaltiJaam,
    Ulemiste,
    VaikeOismae,
    Nomme,
    /// Far from every stop.
    Tartu,
    /// The coordinates in [`Settings::custom_location`].
    Custom,
}

impl FixedPlace {
    /// Those that need no coordinates from the user.
    pub const KNOWN: [Self; 6] = [
        Self::Viru,
        Self::BaltiJaam,
        Self::Ulemiste,
        Self::VaikeOismae,
        Self::Nomme,
        Self::Tartu,
    ];

    pub fn name(self) -> String {
        match self {
            Self::Viru => "Viru".into(),
            Self::BaltiJaam => "Balti jaam".into(),
            Self::Ulemiste => "Ülemiste".into(),
            Self::VaikeOismae => "Väike-Õismäe".into(),
            Self::Nomme => "Nõmme".into(),
            Self::Tartu => "Tartu".into(),
            Self::Custom => tr!("custom-place"),
        }
    }
}

/// How far around the user stops are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum NearbyDistance {
    #[default]
    #[serde(rename = "150m")]
    Near,
    #[serde(rename = "300m")]
    Medium,
    #[serde(rename = "500m")]
    Far,
}

impl NearbyDistance {
    pub const ALL: [Self; 3] = [Self::Near, Self::Medium, Self::Far];

    pub fn meters(self) -> f64 {
        match self {
            Self::Near => 150.0,
            Self::Medium => 300.0,
            Self::Far => 500.0,
        }
    }

    pub fn name(self) -> String {
        tr!("meters", count: self.meters())
    }
}

/// How a departure in the live feed shows when it leaves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveTimes {
    #[default]
    Countdown,
    ClockTime,
}

impl LiveTimes {
    pub const ALL: [Self; 2] = [Self::Countdown, Self::ClockTime];

    pub fn name(self) -> String {
        match self {
            Self::Countdown => tr!("minutes-left"),
            Self::ClockTime => tr!("clock-time"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "et")]
    Estonian,
    #[serde(rename = "ru")]
    Russian,
}

impl Language {
    /// The language's name in itself, so it can be found whatever language
    /// the app is in.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Estonian => "Eesti",
            Self::Russian => "Русский",
        }
    }
}

fn path() -> PathBuf {
    app_data_dir().join("settings.json")
}

/// Whether an earlier start left anything behind: settings, favourites or
/// timetables. Versions before 0.10.0 didn't note their version, so this
/// tells an update from a first start.
pub fn ran_before() -> bool {
    path().exists()
        || app_data_dir().join("favourites.txt").exists()
        || crate::utils::transit::db::path().exists()
}

/// The settings. A missing file means the defaults; an unreadable one is
/// logged and treated the same. Blocking.
pub fn load() -> Settings {
    load_from(&path())
}

/// Replaces the stored settings. Blocking.
pub fn save(settings: &Settings) -> io::Result<()> {
    save_to(&path(), settings)
}

fn load_from(path: &Path) -> Settings {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Settings::default(),
        Err(e) => {
            log::warn!("Could not read the settings: {e}");
            return Settings::default();
        }
    };
    serde_json::from_str(&text).unwrap_or_else(|e| {
        log::warn!("Could not read the settings: {e}");
        Settings::default()
    })
}

/// Written to a temporary file first and moved over the old one, so a crash
/// midway can't leave a half-written file.
fn save_to(path: &Path, settings: &Settings) -> io::Result<()> {
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_string_pretty(settings)?)?;
    fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tasku_peatus_settings_test_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("settings.json")
    }

    #[test]
    fn saved_settings_load_again() {
        let path = temp_file("round_trip");
        for language in [None, Some(Language::Estonian), Some(Language::Russian)] {
            let settings = Settings {
                language,
                start_page: StartPage::Favourites,
                nearby: NearbyFilter {
                    distance: NearbyDistance::Far,
                    transport: ShownTransport {
                        trams: false,
                        ..ShownTransport::default()
                    },
                },
                live_times: LiveTimes::ClockTime,
                check_updates: false,
                developer_mode: true,
                log_details: true,
                fixed_place: Some(FixedPlace::Custom),
                custom_location: Some((59.437, 24.7536)),
                stop_ids: true,
                seen_version: Some("0.10.0".to_string()),
            };
            save_to(&path, &settings).unwrap();
            assert_eq!(load_from(&path), settings);
        }
    }

    #[test]
    fn missing_or_broken_files_mean_the_defaults() {
        let path = temp_file("broken");
        assert_eq!(load_from(&path), Settings::default());
        for text in ["", "not json", r#"{"language":"xx"}"#] {
            fs::write(&path, text).unwrap();
            assert_eq!(load_from(&path), Settings::default(), "{text}");
        }
    }

    #[test]
    fn the_log_is_detailed_only_in_developer_mode() {
        let settings = |developer_mode, log_details| Settings {
            developer_mode,
            log_details,
            ..Settings::default()
        };
        assert!(settings(true, true).detailed_log());
        assert!(!settings(true, false).detailed_log());
        assert!(!settings(false, true).detailed_log());
    }

    #[test]
    fn developer_settings_do_nothing_outside_developer_mode() {
        let mut settings = Settings {
            developer_mode: true,
            fixed_place: Some(FixedPlace::Nomme),
            stop_ids: true,
            ..Settings::default()
        };
        assert_eq!(settings.fixed_location(), Some((59.38790, 24.68360)));
        assert!(settings.shows_stop_ids());
        settings.fixed_place = Some(FixedPlace::Custom);
        assert_eq!(settings.fixed_location(), None, "no coordinates yet");
        settings.custom_location = Some((59.437, 24.7536));
        assert_eq!(settings.fixed_location(), Some((59.437, 24.7536)));
        settings.developer_mode = false;
        assert_eq!(settings.fixed_location(), None);
        assert!(!settings.shows_stop_ids());
    }

    #[test]
    fn every_route_belongs_to_one_kind_of_transport() {
        let only_buses = ShownTransport {
            trams: false,
            trolleybuses: false,
            ..ShownTransport::default()
        };
        assert!(only_buses.shows(&RouteType::Bus("5".into())));
        assert!(only_buses.shows(&RouteType::NightBus("91".into())));
        assert!(!only_buses.shows(&RouteType::Tram("T1".into())));
        assert!(!only_buses.shows(&RouteType::Trol("83".into())));
    }

    #[test]
    fn files_from_other_versions_load() {
        let path = temp_file("versions");
        fs::write(&path, "{}").unwrap();
        assert_eq!(load_from(&path), Settings::default());
        fs::write(&path, r#"{"language":"et","added_later":1}"#).unwrap();
        let settings = load_from(&path);
        assert_eq!(settings.language, Some(Language::Estonian));
        assert!(settings.check_updates, "missing, so the default");
    }
}
