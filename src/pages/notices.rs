use freya::{icons::lucide, prelude::*};

use crate::{
    components::{CARD_LAYER, Loader, prompt_button, route_badge, shadow_behind},
    utils::{
        self,
        notices::{self, Notice, NoticeKind},
    },
};

/// Colour of the disruption marker, from the site's warning triangle.
const DISRUPTION_COLOR: Color = Color::from_rgb(0xe5, 0x39, 0x35);

const MUTED_TEXT: Color = Color::from_rgb(90, 90, 90);

#[derive(Clone, PartialEq)]
enum Feed {
    Loading,
    Loaded(Vec<Notice>),
    Failed(String),
}

/// Disruptions and announcements from transport.tallinn.ee, fetched fresh
/// each time the tab opens.
#[derive(PartialEq)]
pub struct Notices;

impl Component for Notices {
    fn render(&self) -> impl IntoElement {
        let feed = use_state(|| Feed::Loading);

        let load = move || {
            let mut feed = feed;
            feed.set(Feed::Loading);
            spawn(async move {
                match blocking::unblock(notices::fetch).await {
                    Ok(found) => {
                        log::info!("Loaded {} notices", found.len());
                        feed.set(Feed::Loaded(found));
                    }
                    Err(e) => {
                        log::warn!("Could not load notices: {e}");
                        feed.set(Feed::Failed(e));
                    }
                }
            });
        };
        use_hook(load);

        let content = match &*feed.read() {
            Feed::Loading => centred(Loader.into_element()),
            Feed::Failed(_) => centred(
                rect()
                    .center()
                    .spacing(12.0)
                    .color(Color::WHITE)
                    .child(label().text("Could not load the announcements."))
                    .child(prompt_button(
                        "Try again",
                        Some(Color::WHITE.with_a(40)),
                        load,
                    ))
                    .into_element(),
            ),
            Feed::Loaded(found) if found.is_empty() => centred(
                label()
                    .color(Color::WHITE)
                    .text("No announcements right now.")
                    .into_element(),
            ),
            Feed::Loaded(found) => ScrollView::new()
                .width(Size::Fill)
                .height(Size::Fill)
                .child(rect().width(Size::Fill).padding(8.0).spacing(8.0).children(
                    found.iter().map(|notice| {
                        NoticeCard {
                            notice: notice.clone(),
                        }
                        .into_element()
                    }),
                ))
                .into_element(),
        };

        rect().width(Size::Fill).height(Size::Fill).child(content)
    }
}

fn centred(child: Element) -> Element {
    rect().expanded().center().child(child).into_element()
}

/// One notice: its headline, routes and dates; tapping it shows the full
/// text and its links.
#[derive(PartialEq)]
struct NoticeCard {
    notice: Notice,
}

impl Component for NoticeCard {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut expanded = use_state(|| false);
        let (primary, text_primary) = {
            let theme = theme.read();
            (theme.colors.primary, theme.colors.text_primary)
        };
        let notice = &self.notice;
        let open = expanded() && !notice.body.is_empty();
        let title = notice.title.clone();

        let kind_label = match notice.kind {
            NoticeKind::Disruption => "Disruption",
            NoticeKind::Announcement => "Announcement",
        };

        rect().width(Size::Fill).child(shadow_behind(6.0)).child(
            rect()
                .width(Size::Fill)
                .padding(12.0)
                .spacing(8.0)
                .corner_radius(6.0)
                .layer(Layer::Relative(CARD_LAYER))
                .background(primary)
                .color(text_primary)
                .on_press(move |_| {
                    expanded.toggle();
                    log::info!(
                        "{} the notice \"{title}\"",
                        if expanded() { "Opened" } else { "Closed" }
                    );
                })
                .child(
                    rect()
                        .width(Size::Fill)
                        .horizontal()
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
                        .child(label().font_size(13.0).color(MUTED_TEXT).text(
                            if notice.period.is_empty() {
                                kind_label.to_string()
                            } else {
                                format!("{kind_label} · {}", notice.period)
                            },
                        )),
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
                }))
                .maybe_child(open.then(|| {
                    paragraph()
                        .width(Size::Fill)
                        .font_size(14.0)
                        .span(notice.body.clone())
                        .into_element()
                }))
                .maybe_child(open.then(|| {
                    rect()
                        .width(Size::Fill)
                        .spacing(4.0)
                        .children(notice.links.iter().map(|(text, url)| link(text, url)))
                        .into_element()
                })),
        )
    }
}

/// A link from a notice's text, opened in the browser.
fn link(text: &str, url: &str) -> Element {
    let url = url.to_string();
    rect()
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(6.0)
        .padding((6.0, 0.0))
        .on_press(move |e: Event<PressEventData>| {
            e.stop_propagation();
            log::info!("Opened the notice link {url}");
            utils::open_url(&url);
        })
        .child(
            SvgViewer::new(lucide::external_link())
                .color(Color::from_rgb(49, 161, 218))
                .width(Size::px(16.0))
                .height(Size::px(16.0)),
        )
        .child(
            label()
                .font_size(14.0)
                .color(Color::from_rgb(49, 161, 218))
                .text(text.to_string()),
        )
        .into_element()
}
