use freya::{icons::lucide, prelude::*, router::RouterContext};

use crate::{
    app::Route,
    components::{ListCard, list_row},
};

/// Everything that isn't about stops or notices: pages of their own, and links
/// that open in the browser. Pages opened from here have a back arrow in the
/// top bar.
#[derive(PartialEq)]
pub struct More;

impl Component for More {
    fn render(&self) -> impl IntoElement {
        ScrollView::new().child(rect().width(Size::Fill).padding(8.0).child(ListCard(vec![
            list_row(
                Some(lucide::settings()),
                "Settings",
                None,
                Some(lucide::chevron_right()),
                || {
                    RouterContext::get().push(Route::Settings);
                },
            ),
            list_row(
                Some(lucide::scroll_text()),
                "Logs",
                None,
                Some(lucide::chevron_right()),
                || {
                    RouterContext::get().push(Route::Logs);
                },
            ),
        ])))
    }
}
