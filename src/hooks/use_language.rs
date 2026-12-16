use freya::{i18n::use_init_i18n, prelude::*, radio::Radio};

use crate::{
    launch_config::{Data, DataChannel},
    utils::{
        language,
        settings::{Language, Settings},
    },
};

/// Shows the app in the language from the settings, or else the system's,
/// which can have changed whenever the user returns to the app.
pub fn use_language(radio: &Radio<Data, DataChannel>) {
    let settings = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings);
    let mut shown = use_state(|| wanted(&settings.peek()));
    let mut i18n = use_init_i18n(|| {
        log::info!("Language: {:?}", *shown.peek());
        language::config(*shown.peek())
    });
    let focused = use_hook(|| Platform::get().current_window().is_app_focused);

    use_side_effect(move || {
        let _ = *focused.read();
        let wanted = wanted(&settings.read());
        if *shown.peek() != wanted {
            log::info!("Language: {wanted:?}");
            shown.set(wanted);
            i18n.set_language(wanted.id());
        }
    });
}

fn wanted(settings: &Settings) -> Language {
    settings.language.unwrap_or_else(Language::system)
}
