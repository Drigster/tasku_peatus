use std::sync::Arc;

use freya::{
    icons::lucide,
    prelude::*,
    radio::{IntoWritable, use_radio},
};

use crate::{
    components::{Loader, SearchResult, input_keys},
    launch_config::DataChannel,
    utils::{language::tr, search::SearchIndex, transit::db},
};

/// Size of the text typed in the search box.
const SEARCH_FONT_SIZE: f32 = 20.0;

const PLACEHOLDER_COLOR: Color = Color::from_rgb(110, 110, 110);

/// Finds any served stop by name, stop id or SIRI id, forgiving typos.
#[derive(PartialEq)]
pub struct Search;

impl Component for Search {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let radio = use_radio(DataChannel::SearchUpdate);
        let query = radio.slice_mut(DataChannel::SearchUpdate, |s| &mut s.search_query);
        let index = radio.slice_mut(DataChannel::SearchUpdate, |s| {
            &mut s.transit_data.search_index
        });
        let ready = radio.slice(DataChannel::StopsUpdate, |s| {
            &s.transit_data.timetable_ready
        });
        let opened = radio.slice_mut(DataChannel::SearchUpdate, |s| &mut s.opened_stops);
        let mut loading = use_state(|| false);

        // A result the query no longer finds closes, so its live departures
        // aren't fetched while it can't be seen.
        use_side_effect({
            let query = query.clone();
            let index = index.clone();
            let mut opened = opened.clone();
            move || {
                let typed = query.read().clone();
                let found: Vec<String> = match &*index.read() {
                    Some(index) => index
                        .search(&typed)
                        .iter()
                        .map(|stop| stop.stop_id.clone())
                        .collect(),
                    None => return,
                };
                let still_found: Vec<String> = opened
                    .read()
                    .iter()
                    .filter(|id| found.contains(id))
                    .cloned()
                    .collect();
                if still_found.len() != opened.peek().len() {
                    opened.set(still_found);
                }
            }
        });

        // Loaded once, after the startup refresh, so it reads the current
        // timetables.
        use_side_effect({
            let index = index.clone();
            move || {
                if !*ready.read() || index.peek().is_some() || *loading.peek() {
                    return;
                }
                loading.set(true);
                let mut index = index.clone();
                spawn(async move {
                    let started = std::time::Instant::now();
                    let loaded = blocking::unblock(|| -> Result<_, String> {
                        let conn = db::open_reader(&db::path()).map_err(|e| e.to_string())?;
                        db::search_stops(&conn).map_err(|e| e.to_string())
                    })
                    .await;
                    match loaded {
                        Ok(stops) => {
                            log::info!(
                                "Loaded the search index: {} stops in {} ms",
                                stops.len(),
                                started.elapsed().as_millis()
                            );
                            index.set(Some(Arc::new(SearchIndex::new(stops))));
                        }
                        Err(e) => log::error!("Could not load the search index: {e}"),
                    }
                    loading.set(false);
                });
            }
        });

        let (primary, text_primary) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Primary),
                theme.color(ColorRole::TextPrimary),
            )
        };
        let typed = query.read().clone();
        let index = index.read().clone();
        let mut clear_query = query.clone();

        let content = match &index {
            None => centred(Some(Loader.into_element()), None),
            Some(_) if typed.trim().is_empty() => centred(None, Some(tr!("search-hint"))),
            Some(index) => {
                let found = index.search(&typed);
                if found.is_empty() {
                    centred(None, Some(tr!("no-stops-found")))
                } else {
                    ScrollView::new()
                        .width(Size::Fill)
                        .height(Size::Fill)
                        .children(
                            found
                                .into_iter()
                                .map(|stop| SearchResult::new(stop.clone()).into_element()),
                        )
                        .into_element()
                }
            }
        };

        rect()
            .width(Size::Fill)
            .height(Size::Fill)
            .content(Content::Flex)
            .child(
                rect()
                    .width(Size::Fill)
                    .padding(4.0)
                    // The input's text inherits this size.
                    .font_size(SEARCH_FONT_SIZE)
                    .child({
                        let input = Input::new(query.into_writable())
                            .placeholder(tr!("search-placeholder"))
                            .on_pre_key_down(input_keys)
                            // Coming back to a search, its results show first.
                            .auto_focus(typed.is_empty())
                            .width(Size::Fill)
                            .leading(
                                SvgViewer::new(lucide::search())
                                    .color(PLACEHOLDER_COLOR)
                                    .width(Size::px(SEARCH_FONT_SIZE + 4.0))
                                    .height(Size::px(SEARCH_FONT_SIZE + 4.0)),
                            )
                            .padding(Gaps::new(14.0, 12.0, 14.0, 8.0))
                            .corner_radius(6.0)
                            .background(primary)
                            .focus_background(primary)
                            .color(text_primary)
                            .placeholder_color(PLACEHOLDER_COLOR)
                            .border_fill(Color::TRANSPARENT)
                            .focus_border_fill(Color::from_rgb(30, 110, 160));
                        if typed.is_empty() {
                            input
                        } else {
                            input.trailing(
                                rect()
                                    .padding((0.0, 10.0, 0.0, 4.0))
                                    .cursor(CursorIcon::Pointer)
                                    // On desktop the input takes the whole click on mouse down.
                                    .on_pointer_down(|e: Event<PointerEventData>| {
                                        e.stop_propagation();
                                    })
                                    .on_press(move |_| {
                                        log::info!("Cleared the search");
                                        clear_query.set(String::new());
                                    })
                                    .child(
                                        SvgViewer::new(lucide::x())
                                            .color(PLACEHOLDER_COLOR)
                                            .width(Size::px(SEARCH_FONT_SIZE + 4.0))
                                            .height(Size::px(SEARCH_FONT_SIZE + 4.0)),
                                    ),
                            )
                        }
                    }),
            )
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::flex(1.0))
                    .child(content),
            )
    }
}

/// A loader and/or a message in the middle of the page.
fn centred(loader: Option<Element>, message: Option<String>) -> Element {
    rect()
        .expanded()
        .center()
        .maybe_child(loader)
        .maybe_child(message.map(|message| {
            rect()
                .width(Size::Fill)
                .padding((8.0, 16.0, 0.0, 16.0))
                .color(Color::WHITE)
                .child(
                    label()
                        .width(Size::Fill)
                        .text_align(TextAlign::Center)
                        .text(message),
                )
                .into_element()
        }))
        .into_element()
}
