use chrono::{Datelike, NaiveDate};
use freya::{prelude::*, radio::use_radio};

use crate::{
    launch_config::DataChannel,
    utils::{
        changelog::{Group, Item, RELEASES, Release, Run, VERSION},
        language::tr,
        open_url,
        settings::Language,
    },
};

const TEXT_SIZE: f32 = 14.0;
/// How wide the text gets on a wide screen, so that lines stay readable.
const MAX_TEXT_WIDTH: f32 = 480.0;
/// The text that isn't a heading or bold.
const BODY_COLOR: Color = Color::from_argb(200, 255, 255, 255);
const FAINT_COLOR: Color = Color::from_argb(150, 255, 255, 255);
/// How far a nested item is indented.
const NESTED_INDENT: f32 = 16.0;

/// What changed in each version, newest first, from the changelog built
/// into the app.
#[derive(PartialEq)]
pub struct WhatsNew;

impl Component for WhatsNew {
    fn render(&self) -> impl IntoElement {
        use_hook(|| log::info!("Opened what's new"));
        let radio = use_radio(DataChannel::SettingsUpdate);
        let language = radio
            .read()
            .settings
            .language
            .unwrap_or_else(Language::system);

        let mut content = rect()
            .width(Size::Fill)
            .max_width(Size::px(MAX_TEXT_WIDTH))
            .spacing(24.0);
        // The changes are written in English only.
        if language != Language::English {
            content = content.child(
                paragraph()
                    .width(Size::Fill)
                    .font_size(13.0)
                    .color(FAINT_COLOR)
                    .span(tr!("changes-in-english")),
            );
        }
        for (index, release) in RELEASES.iter().enumerate() {
            if index > 0 {
                content = content.child(divider());
            }
            content = content.child(release_block(release));
        }

        ScrollView::new().child(
            rect()
                .width(Size::Fill)
                .padding(24.0)
                .cross_align(Alignment::Center)
                .child(content),
        )
    }
}

/// A release: its version, date and changes.
fn release_block(release: &Release) -> Element {
    let name = if release.is_unreleased() {
        tr!("unreleased")
    } else {
        release.version.clone()
    };
    let date = release.date.as_deref().map(shown_date);
    let current = release.version == VERSION;

    rect()
        .width(Size::Fill)
        .spacing(12.0)
        .child(
            rect()
                .width(Size::Fill)
                .horizontal()
                .spacing(10.0)
                .cross_align(Alignment::Center)
                .child(
                    label()
                        .font_size(20.0)
                        .font_weight(FontWeight::BOLD)
                        .color(Color::WHITE)
                        .text(name),
                )
                .maybe_child(
                    date.map(|date| label().font_size(TEXT_SIZE).color(FAINT_COLOR).text(date)),
                )
                .maybe_child(current.then(this_version_tag)),
        )
        .children(release.groups.iter().map(group_block))
        .into_element()
}

/// "This version", beside the installed version's number.
fn this_version_tag() -> Element {
    rect()
        .padding((2.0, 8.0))
        .corner_radius(10.0)
        .background(Color::WHITE.with_a(50))
        .child(
            label()
                .font_size(12.0)
                .font_weight(FontWeight::MEDIUM)
                .color(Color::WHITE)
                .text(tr!("this-version")),
        )
        .into_element()
}

/// The changes of one kind, under a heading if they have one.
fn group_block(group: &Group) -> Element {
    rect()
        .width(Size::Fill)
        .spacing(6.0)
        .maybe_child(group.title.as_deref().map(|title| {
            label()
                .font_size(15.0)
                .font_weight(FontWeight::BOLD)
                .color(Color::WHITE)
                .text(group_title(title))
        }))
        .children(group.items.iter().map(item_line))
        .into_element()
}

/// The group's heading in the app's language, for the kinds the changelog
/// uses.
fn group_title(title: &str) -> String {
    match title {
        "Added" => tr!("added"),
        "Changed" => tr!("changed"),
        "Fixed" => tr!("fixed"),
        "Removed" => tr!("removed"),
        other => other.to_string(),
    }
}

/// One change, after a bullet. Pressing one with a link opens it.
fn item_line(item: &Item) -> Element {
    let bullet = if item.depth == 0 { "•" } else { "–" };
    let link = item.text.iter().find_map(|run| run.link.clone());
    rect()
        .width(Size::Fill)
        .horizontal()
        .content(Content::Flex)
        .spacing(8.0)
        .padding((0.0, 0.0, 0.0, f32::from(item.depth) * NESTED_INDENT))
        .map(link, |el, url| el.on_press(move |_| open_url(&url)))
        .child(label().font_size(TEXT_SIZE).color(BODY_COLOR).text(bullet))
        .child(
            paragraph()
                .width(Size::flex(1.0))
                .font_size(TEXT_SIZE)
                .color(BODY_COLOR)
                .spans_iter(item.text.iter().map(span)),
        )
        .into_element()
}

/// A run of the change's text, styled.
fn span(run: &Run) -> Span<'static> {
    let mut span = Span::new(run.text.clone());
    if run.bold || run.link.is_some() {
        span = span.color(Color::WHITE);
    }
    if run.bold {
        span = span.font_weight(FontWeight::BOLD);
    }
    if run.code {
        span = span.font_family("monospace");
    }
    if run.link.is_some() {
        span = span.text_decoration(TextDecoration::Underline);
    }
    span
}

/// "2026-12-17" as "17 Dec 2026", in the app's language.
fn shown_date(date: &str) -> String {
    match NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        Ok(day) => tr!(
            "day-of-year",
            day: day.day(),
            month: tr!("month", number: day.month()),
            year: day.year().to_string()
        ),
        Err(_) => date.to_string(),
    }
}

/// A thin line between releases.
fn divider() -> Element {
    rect()
        .width(Size::Fill)
        .height(Size::px(1.0))
        .background(Color::WHITE.with_a(60))
        .into_element()
}
