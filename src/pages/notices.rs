use freya::{
    animation::{AnimNum, Ease, OnCreation, use_animation},
    icons::lucide,
    prelude::*,
    radio::use_radio,
};

use crate::{
    components::{Loader, card_shadow, prompt_button, route_badge},
    launch_config::DataChannel,
    utils::{
        self,
        language::tr,
        notices::{self, Inline, Loaded, Notice, NoticeKind, Period},
    },
};

/// Colour of the disruption marker, from the site's warning triangle.
pub(crate) const DISRUPTION_COLOR: Color = Color::from_rgb(0xe5, 0x39, 0x35);

/// A disruption card's background, a light tint of [`DISRUPTION_COLOR`].
const DISRUPTION_BACKGROUND: Color = Color::from_rgb(0xfd, 0xe4, 0xe2);

const MUTED_TEXT: Color = Color::from_rgb(90, 90, 90);

/// The app's blue, from the theme's secondary colour.
const LINK_COLOR: Color = Color::from_rgb(49, 161, 218);

const BODY_FONT_SIZE: f32 = 14.0;

/// The unread badge's red, for the tag on cards that were unread.
const NEW_COLOR: Color = Color::from_rgb(0xe5, 0x39, 0x35);

/// How long a card takes to open or close, as long as a stop's.
const OPEN_MS: u64 = 200;

#[derive(Clone, PartialEq)]
enum Feed {
    Loading,
    Loaded(Loaded),
    Failed(String),
}

/// Disruptions and announcements from transport.tallinn.ee, fetched fresh
/// each time the tab opens, or the ones saved last time when offline.
#[derive(PartialEq)]
pub struct Notices;

impl Component for Notices {
    fn render(&self) -> impl IntoElement {
        let feed = use_state(|| Feed::Loading);
        let radio = use_radio(DataChannel::NoUpdate);
        let offline = radio.slice_mut(DataChannel::OfflineUpdate, |s| &mut s.offline);
        let shared = radio.slice_mut(DataChannel::NoticesUpdate, |s| &mut s.notices);

        let load = move || {
            let mut feed = feed;
            let mut offline = offline.clone();
            let mut shared = shared.clone();
            feed.set(Feed::Loading);
            spawn(async move {
                match blocking::unblock(notices::load).await {
                    Ok(loaded) => {
                        log::info!(
                            "Loaded {} notices{}",
                            loaded.notices.len(),
                            if loaded.saved_at.is_some() {
                                " (saved copy)"
                            } else {
                                ""
                            }
                        );
                        offline.set_if_modified(loaded.saved_at.is_some());
                        // Shown here, so all of them are read now. The
                        // page keeps showing which were new this time.
                        let unread: Vec<String> = loaded
                            .notices
                            .iter()
                            .filter(|notice| !notice.read)
                            .map(Notice::key)
                            .collect();
                        let mut read = loaded.notices.clone();
                        if !unread.is_empty() {
                            read.iter_mut().for_each(|notice| notice.read = true);
                            spawn(async move {
                                if let Err(e) =
                                    blocking::unblock(move || notices::mark_read(&unread)).await
                                {
                                    log::warn!("Could not mark the notices read: {e}");
                                }
                            });
                        }
                        shared.set(Some(read));
                        feed.set(Feed::Loaded(loaded));
                    }
                    Err(e) => {
                        log::warn!("Could not load notices: {e}");
                        offline.set_if_modified(true);
                        feed.set(Feed::Failed(e));
                    }
                }
            });
        };
        use_hook(load.clone());

        let content = match &*feed.read() {
            Feed::Loading => centred(Loader.into_element()),
            Feed::Failed(_) => centred(
                rect()
                    .center()
                    .spacing(12.0)
                    .color(Color::WHITE)
                    .child(label().text(tr!("notices-failed")))
                    .child(prompt_button(
                        tr!("try-again"),
                        Some(Color::WHITE.with_a(40)),
                        load,
                    ))
                    .into_element(),
            ),
            Feed::Loaded(loaded) => {
                let list = if loaded.notices.is_empty() {
                    centred(
                        label()
                            .color(Color::WHITE)
                            .text(tr!("no-notices"))
                            .into_element(),
                    )
                } else {
                    ScrollView::new()
                        .width(Size::Fill)
                        .height(Size::Fill)
                        .child(
                            rect()
                                .width(Size::Fill)
                                .padding(8.0)
                                .spacing(8.0)
                                .children(notice_list(&loaded.notices)),
                        )
                        .into_element()
                };
                rect()
                    .width(Size::Fill)
                    .height(Size::Fill)
                    .content(Content::Flex)
                    .child(rect().width(Size::Fill).height(Size::flex(1.0)).child(list))
                    .into_element()
            }
        };

        rect().width(Size::Fill).height(Size::Fill).child(content)
    }
}

fn centred(child: Element) -> Element {
    rect().expanded().center().child(child).into_element()
}

/// The cards, with a heading before the earlier ones, and a line saying
/// there are no current ones if so.
fn notice_list(notices: &[Notice]) -> Vec<Element> {
    let mut elements = Vec::new();
    if notices.first().is_some_and(|notice| !notice.current) {
        elements.push(section_note(tr!("no-current-notices")));
    }
    let mut earlier_shown = false;
    for notice in notices {
        if !notice.current && !earlier_shown {
            elements.push(section_heading(tr!("earlier-notices")));
            earlier_shown = true;
        }
        elements.push(
            NoticeCard {
                notice: notice.clone(),
            }
            .into_element(),
        );
    }
    elements
}

fn period_text(period: &Period) -> Option<String> {
    match (&period.start, &period.end) {
        (Some(start), Some(end)) => Some(format!("{start} – {end}")),
        (Some(start), None) => Some(tr!("period-from", date: start.as_str())),
        (None, Some(end)) => Some(tr!("period-until", date: end.as_str())),
        (None, None) => None,
    }
}

fn section_heading(text: String) -> Element {
    label()
        .margin((8.0, 4.0, 0.0, 4.0))
        .font_size(15.0)
        .font_weight(FontWeight::BOLD)
        .color(Color::WHITE)
        .text(text)
        .into_element()
}

fn section_note(text: String) -> Element {
    label()
        .margin((4.0, 4.0, 0.0, 4.0))
        .font_size(14.0)
        .color(Color::WHITE)
        .text(text)
        .into_element()
}

/// One notice: its headline, routes and dates; tapping it slides open the
/// full text.
#[derive(PartialEq)]
struct NoticeCard {
    notice: Notice,
}

impl Component for NoticeCard {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut expanded = use_state(|| false);
        // The body's natural height, measured once it's laid out, so it can
        // slide open to it.
        let mut body_height = use_state(|| 0.0f32);
        let mut animation = use_animation(|conf| {
            conf.on_creation(OnCreation::Nothing);
            (
                AnimNum::new(0., 1.).ease(Ease::InOut).time(OPEN_MS),
                AnimNum::new(0., 90.).ease(Ease::InOut).time(OPEN_MS),
            )
        });
        use_side_effect(move || {
            let open = animation.peek().0.value();
            if expanded() {
                if open != 1.0 && !*animation.is_running().read() {
                    animation.start();
                }
            } else if open != 0.0 && !*animation.is_running().read() {
                animation.reverse();
            }
        });
        let (open, rotation) = {
            let values = animation.read();
            (values.0.value(), values.1.value())
        };

        let (primary, text_primary) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Primary),
                theme.color(ColorRole::TextPrimary),
            )
        };
        let notice = &self.notice;
        let expandable = !notice.body.is_empty();
        let title = notice.title.clone();

        let disruption = notice.kind == NoticeKind::Disruption;
        let kind_label = match notice.kind {
            NoticeKind::Disruption => tr!("disruption"),
            NoticeKind::Announcement => tr!("announcement"),
        };

        // The shadow is on the card itself: a `shadow_behind` element fills
        // its parent, and this card's height comes from its text, so it
        // filled the whole list. The cards don't overlap, so each one is
        // drawn over the shadow of the one before it anyway.
        rect()
            .width(Size::Fill)
            .padding(12.0)
            .corner_radius(6.0)
            .shadow(card_shadow())
            .background(if disruption {
                DISRUPTION_BACKGROUND
            } else {
                primary
            })
            // A thick red edge sets disruptions apart from announcements at
            // a glance.
            .maybe(disruption, |card| {
                card.border(
                    Border::new()
                        .fill(DISRUPTION_COLOR)
                        .width(BorderWidth::new(0.0, 0.0, 0.0, 6.0)),
                )
            })
            .color(text_primary)
            .maybe(expandable, |card| {
                card.on_press(move |_| {
                    expanded.toggle();
                    log::info!(
                        "{} the notice \"{title}\"",
                        if expanded() { "Opened" } else { "Closed" }
                    );
                })
            })
            .child(
                rect()
                    .width(Size::Fill)
                    .spacing(8.0)
                    .child(
                        rect()
                            .width(Size::Fill)
                            .horizontal()
                            .content(Content::Flex)
                            .cross_align(Alignment::Center)
                            .spacing(6.0)
                            .child(
                                SvgViewer::new(match notice.kind {
                                    NoticeKind::Disruption => lucide::triangle_alert(),
                                    NoticeKind::Announcement => lucide::bell(),
                                })
                                .color(match notice.kind {
                                    NoticeKind::Disruption => DISRUPTION_COLOR,
                                    NoticeKind::Announcement => MUTED_TEXT,
                                })
                                .width(Size::px(16.0))
                                .height(Size::px(16.0)),
                            )
                            .child(
                                paragraph()
                                    .width(Size::flex(1.0))
                                    .font_size(13.0)
                                    .color(MUTED_TEXT)
                                    .max_lines(1)
                                    .span(if disruption {
                                        Span::new(kind_label)
                                            .color(DISRUPTION_COLOR)
                                            .font_weight(FontWeight::BOLD)
                                    } else {
                                        Span::new(kind_label)
                                    })
                                    .map(period_text(&notice.period), |line, period| {
                                        line.span(format!(" · {}", period))
                                    }),
                            )
                            // Unread when the tab was opened.
                            .maybe_child((!notice.read).then(new_tag))
                            // Shows the card opens; turns down when it's open.
                            .maybe_child(expandable.then(|| {
                                SvgViewer::new(lucide::chevron_right())
                                    .color(MUTED_TEXT)
                                    .rotation(rotation)
                                    .width(Size::px(20.0))
                                    .height(Size::px(20.0))
                                    .into_element()
                            })),
                    )
                    .child(
                        paragraph()
                            .width(Size::Fill)
                            .font_size(16.0)
                            .font_weight(FontWeight::MEDIUM)
                            .span(notice.title.clone()),
                    )
                    .maybe_child((!notice.routes.is_empty()).then(|| {
                        rect()
                            .width(Size::Fill)
                            .horizontal()
                            .content(Content::wrap_spacing(4.0))
                            .spacing(4.0)
                            .children(
                                notice
                                    .routes
                                    .iter()
                                    .map(|route| route_badge(route, text_primary)),
                            )
                            .into_element()
                    })),
            )
            // Kept while it closes, then dropped. Clipped to the part opened
            // so far; its gap above is inside it, so it opens from nothing.
            .maybe_child((expandable && (expanded() || open > 0.0)).then(|| {
                rect()
                    .width(Size::Fill)
                    .height(Size::px(*body_height.read() * open))
                    .overflow(Overflow::Clip)
                    .child(
                        rect()
                            .width(Size::Fill)
                            .padding((8.0, 0.0, 0.0, 0.0))
                            .spacing(8.0)
                            .on_sized(move |e: Event<SizedEventData>| {
                                let height = e.area.height();
                                if *body_height.peek() != height {
                                    body_height.set(height);
                                }
                            })
                            .children(notice.body.iter().map(|inlines| body_paragraph(inlines))),
                    )
                    .into_element()
            }))
    }
}

/// Marks a notice that was unread when the tab was opened.
fn new_tag() -> Element {
    rect()
        .padding((1.0, 6.0))
        .corner_radius(8.0)
        .background(NEW_COLOR)
        .child(
            label()
                .font_size(11.0)
                .font_weight(FontWeight::BOLD)
                .color(Color::WHITE)
                .text(tr!("new-notice")),
        )
        .into_element()
}

/// One paragraph of a notice's text, its links tappable where they are in
/// it.
fn body_paragraph(inlines: &[Inline]) -> Element {
    inlines
        .iter()
        .fold(
            paragraph().width(Size::Fill).font_size(BODY_FONT_SIZE),
            |paragraph, inline| {
                let weight = if inline.bold {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                };
                match &inline.link {
                    Some(url) => paragraph.child(link(&inline.text, url, weight)),
                    None => paragraph.span(Span::new(inline.text.clone()).font_weight(weight)),
                }
            },
        )
        .into_element()
}

/// A link inside a notice's text, opened in the browser. Its press doesn't
/// reach the card, so the card stays open.
fn link(text: &str, url: &str, weight: FontWeight) -> Element {
    let url = url.to_string();
    rect()
        .on_press(move |e: Event<PressEventData>| {
            e.stop_propagation();
            log::info!("Opened the notice link {url}");
            utils::open_url(&url);
        })
        .child(
            label()
                .font_size(BODY_FONT_SIZE)
                .font_weight(weight)
                .color(LINK_COLOR)
                .text_decoration(TextDecoration::Underline)
                .text(text.to_string()),
        )
        .into_element()
}
