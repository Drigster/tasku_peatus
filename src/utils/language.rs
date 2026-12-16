//! The app's text in the user's language. The texts are in `src/locales/`.

use freya::i18n::{Error, I18nConfig, Locale, langid};

use crate::utils::settings::Language;

const ENGLISH: &str = include_str!("../locales/en.ftl");
const ESTONIAN: &str = include_str!("../locales/et.ftl");
const RUSSIAN: &str = include_str!("../locales/ru.ftl");

/// The message `id` from `src/locales/` in the app's language, with its
/// arguments if it has any: `tr!("minutes", count: 5)`. Only for components:
/// what renders it changes with the language.
macro_rules! tr {
    ($id:literal $(, $name:ident : $value:expr)* $(,)?) => {
        $crate::utils::language::shown($id, freya::i18n::te!($id, $($name: $value),*))
    };
}
pub(crate) use tr;

/// A message as it is shown. One that can't be shows its id instead.
pub fn shown(id: &str, message: Result<String, Error>) -> String {
    match message {
        // Fluent wraps arguments in invisible marks for texts that mix writing
        // directions. None here do, and not every font hides them.
        Ok(message) => message.replace(['\u{2068}', '\u{2069}'], ""),
        Err(e) => {
            log::error!("No text for {id}: {e}");
            id.to_string()
        }
    }
}

impl Language {
    pub fn id(self) -> freya::i18n::LanguageIdentifier {
        match self {
            Self::English => langid!("en"),
            Self::Estonian => langid!("et"),
            Self::Russian => langid!("ru"),
        }
    }

    /// From a locale's name, such as "et_EE.UTF-8" or "ru-RU". English for a
    /// language the app isn't in.
    fn from_locale(locale: &str) -> Self {
        match locale.split(['_', '-', '.', '@']).next() {
            Some("et") => Self::Estonian,
            Some("ru") => Self::Russian,
            _ => Self::English,
        }
    }

    /// The system's language.
    pub fn system() -> Self {
        Self::from_locale(&system_locale())
    }
}

#[cfg(target_os = "android")]
fn system_locale() -> String {
    crate::utils::jni_utils::get_language_android().unwrap_or_else(|e| {
        log::warn!("Could not read the system's language: {e}");
        String::new()
    })
}

#[cfg(not(target_os = "android"))]
fn system_locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

/// Every language of the app, starting in `language`.
pub fn config(language: Language) -> I18nConfig {
    I18nConfig::new(language.id())
        .with_locale(Locale::new_static(Language::English.id(), ENGLISH))
        .with_locale(Locale::new_static(Language::Estonian.id(), ESTONIAN))
        .with_locale(Locale::new_static(Language::Russian.id(), RUSSIAN))
        .with_fallback(Language::English.id())
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        fs,
        path::{Path, PathBuf},
    };

    use fluent::{FluentArgs, FluentBundle, FluentResource};
    use regex::Regex;

    use super::*;

    const ALL: [(Language, &str); 3] = [
        (Language::English, ENGLISH),
        (Language::Estonian, ESTONIAN),
        (Language::Russian, RUSSIAN),
    ];

    /// Every message's id, with the names of its arguments.
    fn messages(text: &str) -> BTreeMap<String, BTreeSet<String>> {
        let argument = Regex::new(r"\$([a-z]+)").unwrap();
        let mut messages = BTreeMap::new();
        let mut id = String::new();
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            if line.starts_with(|c: char| c.is_ascii_lowercase()) {
                id = line.split(" = ").next().unwrap().to_string();
                let first = messages.insert(id.clone(), BTreeSet::new()).is_none();
                assert!(first, "{id} is there twice");
            }
            for found in argument.captures_iter(line) {
                messages.get_mut(&id).unwrap().insert(found[1].to_string());
            }
        }
        messages
    }

    fn source_files(dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                source_files(&path, files);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }

    fn count(language: Language, id: &str, count: u32) -> String {
        format(language, id, &[("count", count), ("number", count)])
    }

    fn kilometers(language: Language, whole: u32, tenth: u32) -> String {
        format(
            language,
            "kilometers",
            &[("whole", whole), ("tenth", tenth)],
        )
    }

    fn format(language: Language, id: &str, values: &[(&'static str, u32)]) -> String {
        let (_, text) = ALL.iter().find(|(other, _)| *other == language).unwrap();
        let mut bundle = FluentBundle::new(vec![language.id()]);
        bundle.set_use_isolating(false);
        bundle
            .add_resource(FluentResource::try_new(text.to_string()).unwrap())
            .unwrap();
        let mut args = FluentArgs::new();
        for (name, value) in values {
            args.set(*name, *value);
        }
        let pattern = bundle.get_message(id).unwrap().value().unwrap();
        let mut errors = Vec::new();
        let shown = bundle.format_pattern(pattern, Some(&args), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        shown.into_owned()
    }

    #[test]
    fn every_language_has_the_same_messages() {
        let english = messages(ENGLISH);
        for (language, text) in ALL {
            if let Err((_, errors)) = FluentResource::try_new(text.to_string()) {
                panic!("{language:?}: {errors:?}");
            }
            assert_eq!(messages(text), english, "{language:?}");
        }
    }

    #[test]
    fn the_app_uses_every_message_and_no_others() {
        let used = Regex::new(r#"\btr!\(\s*"([^"]+)""#).unwrap();
        let mut files = Vec::new();
        source_files(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let used: BTreeSet<String> = files
            .iter()
            .filter(|path| !path.ends_with("utils/language.rs"))
            .flat_map(|path| {
                let source = fs::read_to_string(path).unwrap();
                used.captures_iter(&source)
                    .map(|found| found[1].to_string())
                    .collect::<Vec<_>>()
            })
            .collect();
        let written: BTreeSet<String> = messages(ENGLISH).into_keys().collect();
        assert_eq!(used, written);
    }

    #[test]
    fn units_agree_with_their_number() {
        use Language::*;
        for (language, number, unit) in [
            (English, 1, "minute"),
            (English, 2, "minutes"),
            (Estonian, 1, "minut"),
            (Estonian, 21, "minutit"),
            (Russian, 1, "минута"),
            (Russian, 3, "минуты"),
            (Russian, 5, "минут"),
            (Russian, 11, "минут"),
            (Russian, 21, "минута"),
        ] {
            assert_eq!(count(language, "minutes", number), unit, "{number}");
        }
        assert_eq!(count(Russian, "in-minutes", 21), "через 21 минуту");
        assert_eq!(count(Estonian, "month", 3), "märts");
        assert_eq!(count(English, "month", 12), "Dec");
    }

    #[test]
    fn kilometers_leave_out_a_zero_tenth() {
        use Language::*;
        assert_eq!(kilometers(English, 5, 0), "5 km");
        assert_eq!(kilometers(English, 1, 5), "1.5 km");
        assert_eq!(kilometers(Estonian, 1, 5), "1,5 km");
        assert_eq!(kilometers(Russian, 2, 1), "2,1 км");
    }

    #[test]
    fn the_system_language_is_read_from_its_locale() {
        for (locale, language) in [
            ("et_EE.UTF-8", Language::Estonian),
            ("ru-RU", Language::Russian),
            ("ru", Language::Russian),
            ("en_US.UTF-8", Language::English),
            ("lv_LV", Language::English),
            ("C", Language::English),
            ("", Language::English),
        ] {
            assert_eq!(Language::from_locale(locale), language, "{locale}");
        }
    }
}
