use freya::{icons::lucide, prelude::*, radio::use_radio, router::RouterContext};

use crate::{
    app::Route,
    components::{ListCard, list_row},
    launch_config::DataChannel,
};

/// Everything that isn't about stops or notices: pages of their own, and links
/// that open in the browser. Pages opened from here have a back arrow in the
/// top bar.
#[derive(PartialEq)]
pub struct More;

impl Component for More {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::SettingsUpdate);

        let mut rows = vec![page_row(lucide::settings(), "Settings", Route::Settings)];
        if radio.read().settings.developer_mode {
            rows.push(page_row(lucide::scroll_text(), "Logs", Route::Logs));
        }

        ScrollView::new().child(rect().width(Size::Fill).padding(8.0).child(ListCard(rows)))
    }
}

/// A row that opens a page.
fn page_row(icon: Bytes, name: &'static str, page: Route) -> Element {
    list_row(
        Some(icon),
        name,
        None,
        Some(lucide::chevron_right()),
        move || {
            RouterContext::get().push(page.clone());
        },
    )
}
