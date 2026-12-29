use freya::{icons::lucide, prelude::*, radio::use_radio, router::RouterContext};

use crate::{
    app::Route,
    components::{ListCard, list_row},
    launch_config::DataChannel,
    pages::open_log,
    utils::language::tr,
};

/// Everything that isn't about stops or notices: pages of their own, and links
/// that open in the browser. Pages opened from here have a back arrow in the
/// top bar.
#[derive(PartialEq)]
pub struct More;

impl Component for More {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::SettingsUpdate);

        let mut rows = vec![
            page_row(lucide::settings(), tr!("settings"), || {
                RouterContext::get().push(Route::Settings);
            }),
            page_row(lucide::sparkles(), tr!("whats-new"), || {
                RouterContext::get().push(Route::WhatsNew);
            }),
            page_row(lucide::info(), tr!("about"), || {
                RouterContext::get().push(Route::About);
            }),
        ];
        if radio.read().settings.developer_mode {
            let shown = radio.slice_mut(DataChannel::ShownLogUpdate, |s| &mut s.shown_log);
            rows.push(page_row(lucide::scroll_text(), tr!("logs"), move || {
                open_log(&shown, None)
            }));
        }

        ScrollView::new().child(rect().width(Size::Fill).padding(8.0).child(ListCard(rows)))
    }
}

/// A row that opens a page.
fn page_row(icon: Bytes, name: String, open: impl Fn() + 'static) -> Element {
    list_row(Some(icon), name, None, Some(lucide::chevron_right()), open)
}
