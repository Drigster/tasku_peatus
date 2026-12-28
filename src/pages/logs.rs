use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use freya::{
    prelude::*,
    radio::{RadioSliceMut, use_radio},
    router::RouterContext,
};

use crate::{
    app::Route,
    launch_config::{Data, DataChannel},
    utils::{language::tr, log_file},
};

/// Which session's log the page shows; see [`Data::shown_log`].
pub(crate) type ShownLog = RadioSliceMut<Data, Option<PathBuf>, DataChannel>;

/// How much of the end of the log the page shows.
pub(crate) const SHOWN_BYTES: u64 = 64 * 1024;

/// How long to give the first lines to lay out before scrolling to the end.
const LAYOUT_WAIT: Duration = Duration::from_millis(100);

/// How often the page looks for new lines.
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// The app's log, newest line at the bottom: this session's, where new lines
/// show up as they are written, or one of the sessions before it, picked on the
/// settings page.
#[derive(PartialEq)]
pub struct Logs;

/// Opens the logs page at `session`, or at this session's log.
pub(crate) fn open_log(shown: &ShownLog, session: Option<PathBuf>) {
    shown.clone().set_if_modified(session);
    RouterContext::get().push(Route::Logs);
}

impl Component for Logs {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut text = use_state(|| None::<Result<String, String>>);
        let mut scroll_controller = use_scroll_controller(ScrollConfig::default);

        let radio = use_radio(DataChannel::ShownLogUpdate);
        let shown = radio.slice_mut(DataChannel::ShownLogUpdate, |s| &mut s.shown_log);

        use_hook(|| log::info!("Opened the logs page"));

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
            (
                theme.color(ColorRole::Primary),
                theme.color(ColorRole::TextPrimary),
            )
        };

        let lines: Vec<Element> = match &*text.read() {
            None => vec![message(&tr!("loading"), text_primary)],
            Some(Err(e)) => vec![message(&tr!("log-failed", error: e.as_str()), text_primary)],
            Some(Ok(text)) if text.is_empty() => vec![message(&tr!("log-empty"), text_primary)],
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

        rect().expanded().padding(4.0).child(
            rect()
                .expanded()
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
        )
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
