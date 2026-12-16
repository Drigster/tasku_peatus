use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use chrono::Local;
use freya::{icons::lucide, prelude::*, radio::use_radio};

use crate::{
    components::{BottomSheet, ListCard, list_option_row, list_row},
    launch_config::DataChannel,
    utils::{
        log_file::{self, Session},
        text_utils::short_date_time,
    },
};

/// How much of the end of the log the page shows.
pub(crate) const SHOWN_BYTES: u64 = 64 * 1024;

/// How long to give the first lines to lay out before scrolling to the end.
const LAYOUT_WAIT: Duration = Duration::from_millis(100);

/// What the session still running is called.
const THIS_SESSION: &str = "This one";

/// How often the page looks for new lines.
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// The app's log, newest line at the bottom: this session's, where new lines
/// show up as they are written, or one of the sessions before it.
#[derive(PartialEq)]
pub struct Logs;

impl Component for Logs {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut text = use_state(|| None::<Result<String, String>>);
        let mut scroll_controller = use_scroll_controller(ScrollConfig::default);

        let radio = use_radio(DataChannel::ShownLogUpdate);
        let shown = radio.slice_mut(DataChannel::ShownLogUpdate, |s| &mut s.shown_log);
        let mut sessions = use_state(Vec::<Session>::new);
        let mut sheet_open = use_state(|| false);

        use_hook({
            let mut shown = shown.clone();
            move || {
                log::info!("Opened the logs page");
                shown.set_if_modified(None);
                spawn(async move {
                    sessions.set(blocking::unblock(log_file::earlier_sessions).await);
                });
            }
        });

        // Counts the sessions picked, so reading one stops once another is.
        let picked = use_hook(|| Rc::new(Cell::new(0_u32)));
        use_side_effect({
            let shown = shown.clone();
            move || {
                let session = shown.read().clone();
                let turn = picked.get() + 1;
                picked.set(turn);
                let picked = picked.clone();
                text.set(None);
                // Stops when the page closes: the task belongs to its scope.
                spawn(async move {
                    loop {
                        let path = session.clone();
                        let read = blocking::unblock(move || {
                            log_file::read_tail(path.as_deref(), SHOWN_BYTES)
                        })
                        .await
                        .map_err(|e| e.to_string());
                        if picked.get() != turn {
                            return;
                        }
                        if text.peek().as_ref() != Some(&read) {
                            // Opens at the newest line. Later lines are added
                            // below without moving what is being read.
                            let first = text.peek().is_none();
                            text.set(Some(read));
                            if first {
                                // The end is measured from the laid-out lines,
                                // so ask once they have been laid out.
                                smol::Timer::after(LAYOUT_WAIT).await;
                                scroll_controller
                                    .scroll_to(ScrollPosition::End, Direction::Vertical);
                            }
                        }
                        if session.is_some() {
                            // Nothing is added to an earlier one.
                            return;
                        }
                        smol::Timer::after(REFRESH_INTERVAL).await;
                        if picked.get() != turn {
                            return;
                        }
                    }
                });
            }
        });

        let (background, text_primary) = {
            let theme = theme.read();
            (theme.colors.primary, theme.colors.text_primary)
        };

        let lines: Vec<Element> = match &*text.read() {
            None => vec![message("Loading…", text_primary)],
            Some(Err(e)) => vec![message(&format!("Can't read the log: {e}"), text_primary)],
            Some(Ok(text)) if text.is_empty() => vec![message("The log is empty", text_primary)],
            Some(Ok(text)) => text
                .lines()
                .map(|line| {
                    label()
                        .width(Size::Fill)
                        .color(level_color(line, text_primary))
                        .font_size(12.0)
                        .font_family("monospace")
                        .text(line.to_string())
                        .into_element()
                })
                .collect(),
        };

        let today = Local::now().date_naive();
        let current = shown.read().clone();
        let mut options: Vec<(String, Option<PathBuf>)> = vec![(THIS_SESSION.to_string(), None)];
        options.extend(sessions.read().iter().map(|session| {
            (
                short_date_time(session.started, today),
                Some(session.path.clone()),
            )
        }));
        let current_name = options
            .iter()
            .find(|(_, path)| *path == current)
            .map_or(THIS_SESSION.to_string(), |(name, _)| name.clone());
        let options = options
            .into_iter()
            .map(|(name, path)| {
                let shown = shown.clone();
                let selected = path == current;
                list_option_row(name, selected, move || {
                    let (mut shown, mut sheet_open) = (shown.clone(), sheet_open);
                    shown.set_if_modified(path.clone());
                    sheet_open.set(false);
                })
            })
            .collect();

        rect()
            .expanded()
            .child(
                rect()
                    .expanded()
                    .padding(4.0)
                    .spacing(4.0)
                    .content(Content::Flex)
                    .child(ListCard(vec![list_row(
                        Some(lucide::history()),
                        "Session",
                        Some(current_name.into()),
                        Some(lucide::chevron_right()),
                        move || {
                            let mut sheet_open = sheet_open;
                            sheet_open.set(true);
                        },
                    )]))
                    .child(
                        rect()
                            .width(Size::Fill)
                            .height(Size::flex(1.0))
                            .corner_radius(6.0)
                            .background(background)
                            .padding(8.0)
                            .child(
                                ScrollView::new_controlled(scroll_controller)
                                    .width(Size::Fill)
                                    .height(Size::Fill)
                                    .spacing(2.0)
                                    .children(lines),
                            ),
                    ),
            )
            .child(BottomSheet::new(
                *sheet_open.read(),
                lucide::history(),
                "Session",
                ListCard(options),
                move |_| sheet_open.set(false),
            ))
    }
}

fn message(text: &str, color: Color) -> Element {
    label()
        .color(color)
        .font_size(14.0)
        .text(text.to_string())
        .into_element()
}

/// Warnings and errors stand out.
fn level_color(line: &str, normal: Color) -> Color {
    // Lines are "date time LEVEL target: message".
    match line.split_whitespace().nth(2) {
        Some("ERROR") => Color::from_rgb(0xb0, 0x1c, 0x1c),
        Some("WARN") => Color::from_rgb(0xa0, 0x5a, 0x00),
        _ => normal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_and_errors_are_coloured() {
        let normal = Color::BLACK;
        let line = |level: &str| format!("2026-12-03 20:47:05.123 {level:<5} hooks: text");
        assert_eq!(level_color(&line("INFO"), normal), normal);
        assert_ne!(level_color(&line("WARN"), normal), normal);
        assert_ne!(level_color(&line("ERROR"), normal), normal);
        assert_eq!(level_color("not a log line", normal), normal);
    }
}
