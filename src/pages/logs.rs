use std::time::Duration;

use freya::prelude::*;

use crate::utils::log_file;

/// How much of the end of the log the page shows.
pub(crate) const SHOWN_BYTES: u64 = 64 * 1024;

/// How long to give the first lines to lay out before scrolling to the end.
const LAYOUT_WAIT: Duration = Duration::from_millis(100);

/// How often the page looks for new lines.
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// The app's log file, newest line at the bottom. New lines show up as they
/// are written.
#[derive(PartialEq)]
pub struct Logs;

impl Component for Logs {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut text = use_state(|| None::<Result<String, String>>);
        let mut scroll_controller = use_scroll_controller(ScrollConfig::default);

        use_hook(move || {
            log::info!("Opened the logs page");
            // Stops when the page closes: the task belongs to its scope.
            spawn(async move {
                loop {
                    let read = blocking::unblock(|| log_file::read_tail(SHOWN_BYTES))
                        .await
                        .map_err(|e| e.to_string());
                    if text.peek().as_ref() != Some(&read) {
                        // Opens at the newest line. Later lines are added
                        // below without moving what is being read.
                        let first = text.peek().is_none();
                        text.set(Some(read));
                        if first {
                            // The end is measured from the laid-out lines,
                            // so ask once they have been laid out.
                            smol::Timer::after(LAYOUT_WAIT).await;
                            scroll_controller.scroll_to(ScrollPosition::End, Direction::Vertical);
                        }
                    }
                    smol::Timer::after(REFRESH_INTERVAL).await;
                }
            });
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

        rect()
            .width(Size::Fill)
            .height(Size::Fill)
            .padding(4.0)
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::Fill)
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
