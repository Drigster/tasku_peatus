use freya::{
    animation::{AnimNum, Ease, OnCreation, use_animation},
    icons::lucide,
    prelude::*,
    radio::use_radio,
};

use crate::{
    components::{
        CARD_LAYER, FavouriteStar, STOP_ID_COLOR, StopDepartures, card_shadow, route_badge,
        stop_ids,
    },
    launch_config::DataChannel,
    utils::transit::{db::SearchStop, parsers::stops::StopRadius},
};

/// One search result: the stop and the routes that stop there. Tapping it
/// opens its departure rows below, and only then are its timetable and live
/// departures loaded.
#[derive(Clone, PartialEq)]
pub struct SearchResult {
    stop: SearchStop,
}

impl SearchResult {
    pub fn new(stop: SearchStop) -> Self {
        Self { stop }
    }
}

impl Component for SearchResult {
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.stop.stop_id)
    }

    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let radio = use_radio(DataChannel::SearchUpdate);
        let mut opened = radio.slice_mut(DataChannel::SearchUpdate, |s| &mut s.opened_stops);
        let settings = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings);
        let ids = if settings.read().shows_stop_ids() {
            stop_ids(&self.stop.stop_id, &self.stop.siri_id)
        } else {
            self.stop.stop_id.clone()
        };
        let is_open = opened.read().contains(&self.stop.stop_id);
        let mut animation = use_animation(move |conf| {
            // Results opened before a tab switch come back open.
            conf.on_creation(if is_open {
                OnCreation::Finish
            } else {
                OnCreation::Nothing
            });
            (
                AnimNum::new(0., 100.).ease(Ease::InOut).time(200),
                AnimNum::new(0., 90.).ease(Ease::InOut).time(200),
            )
        });

        use_side_effect({
            let opened = opened.clone();
            let stop_id = self.stop.stop_id.clone();
            move || {
                let open = opened.read().contains(&stop_id);
                if open {
                    if animation.peek().0.value() != 100.0 && !*animation.is_running().read() {
                        animation.start();
                    }
                } else if animation.peek().0.value() != 0.0 && !*animation.is_running().read() {
                    animation.reverse();
                }
            }
        });

        let height = animation.read().0.value();
        let rotation = animation.read().1.value();
        let (primary, text_primary) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Primary),
                theme.color(ColorRole::TextPrimary),
            )
        };

        let stop = StopRadius {
            stop_id: self.stop.stop_id.clone(),
            siri_id: self.stop.siri_id.clone(),
            name: self.stop.name.clone(),
            sister_id: self.stop.sister_id.clone(),
            distance: None,
        };
        let name = self.stop.name.clone();
        let stop_id = self.stop.stop_id.clone();

        rect()
            .width(Size::Fill)
            .child(
                rect().width(Size::Fill).margin((0.0, 4.0, 4.0, 4.0)).child(
                    rect()
                        .width(Size::Fill)
                        .corner_radius(6.0)
                        .layer(Layer::Relative(CARD_LAYER))
                        // On the card itself rather than a `shadow_behind`
                        // element: Freya misplaces absolutely positioned
                        // elements in a list whose items move, and stacked
                        // the shadows of several results under one card.
                        // The results after this one are drawn over its
                        // shadow, as with a separate element.
                        .shadow(card_shadow())
                        .background(primary)
                        .padding((4.0, 0.0, 6.0, 0.0))
                        .direction(Direction::Horizontal)
                        .content(Content::Flex)
                        .child(
                            rect()
                                .width(Size::flex(1.0))
                                .direction(Direction::Horizontal)
                                .on_press(move |_| {
                                    let open = !opened.peek().contains(&stop_id);
                                    log::info!(
                                        "{} search result {name} ({stop_id})",
                                        if open { "Opened" } else { "Closed" }
                                    );
                                    let mut ids = opened.write();
                                    if open {
                                        ids.push(stop_id.clone());
                                    } else {
                                        ids.retain(|id| id != &stop_id);
                                    }
                                })
                                .child(
                                    rect()
                                        .width(Size::px(35.0))
                                        .height(Size::px(35.0))
                                        .padding(2.0)
                                        .center()
                                        .child(
                                            SvgViewer::new(lucide::chevron_right())
                                                .rotation(rotation)
                                                .width(Size::Fill)
                                                .height(Size::Fill),
                                        ),
                                )
                                .child(
                                    rect()
                                        .width(Size::flex(1.0))
                                        .spacing(4.0)
                                        .child(
                                            rect()
                                                .height(Size::px(35.0))
                                                .direction(Direction::Horizontal)
                                                .cross_align(Alignment::Center)
                                                .spacing(8.0)
                                                .child(
                                                    label()
                                                        .color(text_primary)
                                                        .font_size(20.0)
                                                        .max_lines(1)
                                                        .text(self.stop.name.clone()),
                                                )
                                                .child(
                                                    label()
                                                        .color(STOP_ID_COLOR)
                                                        .font_size(13.0)
                                                        .text(ids),
                                                ),
                                        )
                                        .child(
                                            rect()
                                                .width(Size::Fill)
                                                .direction(Direction::Horizontal)
                                                .content(Content::Wrap {
                                                    wrap_spacing: Some(4.0),
                                                })
                                                .spacing(4.0)
                                                .children(
                                                    self.stop.routes.iter().map(|route| {
                                                        route_badge(route, text_primary)
                                                    }),
                                                ),
                                        ),
                                ),
                        )
                        .child(FavouriteStar::new(&stop)),
                ),
            )
            .maybe_child((is_open || height > 0.0).then(|| {
                rect()
                    .width(Size::Fill)
                    .visible_height(VisibleSize::inner_percent(height))
                    .padding((0.0, 4.0, 4.0, 4.0))
                    .overflow(Overflow::Clip)
                    .child(StopDepartures::new(&stop))
                    .into_element()
            }))
    }
}
