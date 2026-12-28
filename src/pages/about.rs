use std::time::Duration;

use freya::{prelude::*, radio::use_radio, router::RouterContext};

use crate::{
    app::Route,
    launch_config::DataChannel,
    pages::change_settings,
    utils::{language::tr, open_url},
};

/// Where the timetables, live departures and notices come from.
const DATA_NAME: &str = "transport.tallinn.ee";
const DATA_URL: &str = "https://transport.tallinn.ee";
const SOURCE_NAME: &str = "GitHub";
const SOURCE_URL: &str = "https://github.com/Drigster/tasku_peatus";
const AUTHOR_NAME: &str = "Drigster";
const AUTHOR_URL: &str = "https://github.com/Drigster";
const AVATAR_SIZE: f32 = 48.0;
/// 120 % of the 112 px it started at.
const LOGO_SIZE: f32 = 134.0;
/// How wide the text gets on a wide screen, so that lines stay readable.
const MAX_TEXT_WIDTH: f32 = 480.0;

/// How many quick presses on the version switch developer mode on.
const DEVELOPER_PRESSES: u32 = 7;

/// From how many presses left the version says so, so that a stray press or
/// two changes nothing on the page.
const PRESSES_LEFT_SHOWN: u32 = 3;

/// How long after the last press the count starts over.
const PRESS_PAUSE: Duration = Duration::from_millis(1500);

const TEXT_SIZE: f32 = 14.0;
/// The text that isn't a heading or a link.
const BODY_COLOR: Color = Color::from_argb(200, 255, 255, 255);
const FAINT_COLOR: Color = Color::from_argb(150, 255, 255, 255);

/// The app's version, who made it, where its data comes from, what it sends
/// where and where its source code is, as plain text.
#[derive(PartialEq)]
pub struct About;

impl Component for About {
    fn render(&self) -> impl IntoElement {
        use_hook(|| log::info!("Opened the about page"));

        let sections = [
            (
                tr!("data"),
                vec![
                    link_text(tr!("about-data", source: DATA_NAME), DATA_NAME, DATA_URL),
                    body(tr!("about-disclaimer")),
                ],
            ),
            (
                tr!("privacy"),
                vec![body(tr!("about-promise")), body(privacy_text())],
            ),
            (
                tr!("source-code"),
                vec![
                    link_text(
                        tr!("about-source", source: SOURCE_NAME),
                        SOURCE_NAME,
                        SOURCE_URL,
                    ),
                    licences_link(),
                ],
            ),
        ];

        // A line above the first section, between the sections and below the
        // last one.
        let mut content = rect()
            .width(Size::Fill)
            .max_width(Size::px(MAX_TEXT_WIDTH))
            .spacing(24.0)
            .child(header())
            .child(divider());
        for (index, (heading, body)) in sections.into_iter().enumerate() {
            if index > 0 {
                content = content.child(divider());
            }
            content = content.child(section(heading, body));
        }
        content = content.child(divider()).child(author()).child(VersionText);

        ScrollView::new().child(
            rect()
                .width(Size::Fill)
                .padding(24.0)
                .cross_align(Alignment::Center)
                .child(content),
        )
    }
}

/// The logo, the app's name and what it does, centred.
fn header() -> Element {
    rect()
        .width(Size::Fill)
        .spacing(12.0)
        .cross_align(Alignment::Center)
        .child(
            SvgViewer::new(Bytes::from_static(include_bytes!("../assets/logo.svg")))
                .width(Size::px(LOGO_SIZE))
                .height(Size::px(LOGO_SIZE)),
        )
        .child(
            label()
                .font_size(22.0)
                .font_weight(FontWeight::MEDIUM)
                .color(Color::WHITE)
                .text("Tasku Peatus"),
        )
        .child(text(
            vec![Span::new(tr!("about-description"))],
            TextAlign::Center,
        ))
        .into_element()
}

/// A heading and the text under it, aligned to the start.
fn section(heading: String, body: Vec<Element>) -> Element {
    rect()
        .width(Size::Fill)
        .spacing(6.0)
        .child(
            label()
                .font_size(16.0)
                .font_weight(FontWeight::BOLD)
                .color(Color::WHITE)
                .text(heading),
        )
        .children(body)
        .into_element()
}

/// A thin line above, between and below the sections.
fn divider() -> Element {
    rect()
        .width(Size::Fill)
        .height(Size::px(1.0))
        .background(Color::WHITE.with_a(60))
        .into_element()
}

/// The author's round picture, `size` across.
fn avatar(size: f32) -> Element {
    rect()
        .width(Size::px(size))
        .height(Size::px(size))
        .corner_radius(size / 2.0)
        .overflow(Overflow::Clip)
        .child(
            ImageViewer::new(("author", include_bytes!("../assets/author.png")))
                .width(Size::Fill)
                .height(Size::Fill),
        )
        .into_element()
}

/// "Made by Drigster", with the name linking to their GitHub profile.
fn author_spans() -> Vec<Span<'static>> {
    link_spans(tr!("about-author", author: AUTHOR_NAME), AUTHOR_NAME)
}

/// The author's picture with their name under it, centred.
fn author() -> Element {
    rect()
        .width(Size::Fill)
        .spacing(8.0)
        .cross_align(Alignment::Center)
        .child(avatar(AVATAR_SIZE))
        .child(
            rect()
                .width(Size::Fill)
                .on_press(move |_| open_url(AUTHOR_URL))
                .child(text(author_spans(), TextAlign::Center)),
        )
        .into_element()
}

/// What the app sends where. Without self-updating it never contacts GitHub.
fn privacy_text() -> String {
    if cfg!(feature = "self-update") {
        tr!("about-privacy-updates")
    } else {
        tr!("about-privacy")
    }
}

/// A paragraph of body text.
fn text(spans: Vec<Span<'static>>, align: TextAlign) -> Paragraph {
    paragraph()
        .width(Size::Fill)
        .text_align(align)
        .font_size(TEXT_SIZE)
        .color(BODY_COLOR)
        .spans_iter(spans.into_iter())
}

/// A paragraph of body text, aligned to the start.
fn body(sentence: String) -> Element {
    text(vec![Span::new(sentence)], TextAlign::Start).into_element()
}

/// `sentence` split around `name`, which is shown as a link.
fn link_spans(sentence: String, name: &str) -> Vec<Span<'static>> {
    // The translation decides where the name goes in the sentence.
    match sentence.split_once(name) {
        Some((before, after)) => vec![
            Span::new(before.to_string()),
            link_span(name.to_string()),
            Span::new(after.to_string()),
        ],
        None => vec![Span::new(sentence)],
    }
}

/// `sentence` with `name` in it shown as a link. Pressing it opens `url`.
fn link_text(sentence: String, name: &str, url: &'static str) -> Element {
    let spans = link_spans(sentence, name);
    rect()
        .width(Size::Fill)
        .on_press(move |_| open_url(url))
        .child(text(spans, TextAlign::Start))
        .into_element()
}

/// Text that opens something when pressed: brighter than the body text,
/// bold and underlined.
fn link_span(text: String) -> Span<'static> {
    Span::new(text)
        .color(Color::WHITE)
        .font_weight(FontWeight::BOLD)
        .text_decoration(TextDecoration::Underline)
}

/// Opens the licences of the libraries the app is built with.
fn licences_link() -> Element {
    rect()
        .width(Size::Fill)
        .on_press(|_| {
            RouterContext::get().push(Route::Licences);
        })
        .child(text(
            vec![link_span(tr!("about-licences"))],
            TextAlign::Start,
        ))
        .into_element()
}

/// The app's version, small and faint. Pressing it repeatedly switches
/// developer mode on.
#[derive(PartialEq)]
struct VersionText;

impl Component for VersionText {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::SettingsUpdate);
        let settings = radio.slice_mut(DataChannel::SettingsUpdate, |s| &mut s.settings);
        let presses = use_state(|| 0_u32);

        let version = tr!("about-version", version: env!("CARGO_PKG_VERSION"));
        let left = DEVELOPER_PRESSES.saturating_sub(*presses.read());
        let shown = if settings.read().developer_mode {
            format!("{version} · {}", tr!("developer-mode"))
        } else if left <= PRESSES_LEFT_SHOWN {
            tr!("taps-left", count: left)
        } else {
            version
        };

        rect()
            .width(Size::Fill)
            .on_press(move |_| {
                let mut presses = presses;
                if settings.peek().developer_mode {
                    return;
                }
                let count = *presses.peek() + 1;
                if count >= DEVELOPER_PRESSES {
                    presses.set(0);
                    log::info!("Developer mode switched on");
                    change_settings(&settings, |s| s.developer_mode = true);
                    return;
                }
                presses.set(count);
                spawn(async move {
                    smol::Timer::after(PRESS_PAUSE).await;
                    if *presses.peek() == count {
                        presses.set(0);
                    }
                });
            })
            .child(
                text(vec![Span::new(shown)], TextAlign::Center)
                    .font_size(12.0)
                    .color(FAINT_COLOR),
            )
    }
}
