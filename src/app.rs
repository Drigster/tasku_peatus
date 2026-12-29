use freya::{
    prelude::*,
    radio::use_radio,
    router::{Routable, Router, RouterConfig},
};

use crate::{
    hooks::{use_departures, use_language, use_location, use_notices, use_stops, use_ticker},
    launch_config::{Data, DataChannel},
    utils::settings::StartPage,
};
use crate::{
    layouts::AppLayout,
    pages::{
        About, CustomLocation, Favourites, Licences, Logs, More, Notices, Search, Settings,
        Timetable, WhatsNew,
    },
};

fn custom_theme() -> Theme {
    let mut theme = dark_theme();
    theme.name = "custom";
    for (role, color) in [
        (ColorRole::Primary, Color::from_rgb(227, 227, 227)),
        (ColorRole::Secondary, Color::from_rgb(49, 161, 218)),
        (ColorRole::TextPrimary, Color::BLACK),
        (ColorRole::TextSecondary, Color::WHITE),
    ] {
        theme.set_var(role.key(), color);
    }
    theme
}

pub fn app() -> impl IntoElement {
    use_init_theme(custom_theme);

    let radio = use_radio::<Data, DataChannel>(DataChannel::NoUpdate);
    use_language(&radio);
    use_stops(&radio);
    use_location(&radio);
    use_departures(&radio);
    use_ticker(&radio);
    use_notices(&radio);

    let start_page = Route::from(radio.read().settings.start_page);
    Router::<Route>::new(move || RouterConfig::default().with_initial_path(start_page.clone()))
}

#[derive(Routable, Clone, PartialEq)]
#[rustfmt::skip]
pub enum Route {
    #[layout(AppLayout)]
        #[route("/")]
        Timetable,
        #[route("/favourites")]
        Favourites,
        #[route("/search")]
        Search,
        #[route("/notices")]
        Notices,
        #[route("/more")]
        More,
        #[route("/settings")]
        Settings,
        #[route("/about")]
        About,
        #[route("/licences")]
        Licences,
        #[route("/whats-new")]
        WhatsNew,
        #[route("/custom-location")]
        CustomLocation,
        #[route("/logs")]
        Logs,
}

impl From<StartPage> for Route {
    fn from(page: StartPage) -> Self {
        match page {
            StartPage::Nearby => Route::Timetable,
            StartPage::Favourites => Route::Favourites,
            StartPage::Search => Route::Search,
        }
    }
}
