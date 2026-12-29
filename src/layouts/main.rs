use std::{path::PathBuf, time::Duration};

use freya::{
    clipboard::Clipboard,
    icons::lucide,
    prelude::*,
    radio::use_radio,
    router::{Outlet, RouterContext},
};

use crate::{
    app::Route,
    components::{OfflinePrompt, RebuildPrompt, WhatsNewPrompt, prompt_button, update_prompt},
    hooks::{close_on_back, use_back_handler},
    launch_config::DataChannel,
    pages::{DISRUPTION_COLOR, SHOWN_BYTES},
    utils::{language::tr, log_file, notices::Notice},
};

/// The space the system bars take at the top, right, bottom and left of the
/// window. It doesn't change per frame, so it is resolved once: on Android
/// that is a full JNI round trip (attach thread, load class by name, static
/// call) and must not run on every render.
pub(crate) fn bar_insets() -> (f32, f32, f32, f32) {
    #[cfg(target_os = "android")]
    {
        /// Physical pixels per logical one.
        const SCALE: f32 = 2.625;
        static INSETS: std::sync::LazyLock<(f32, f32, f32, f32)> =
            std::sync::LazyLock::new(|| match crate::utils::jni_utils::get_bar_sizes() {
                Ok((top, right, bottom, left)) => {
                    (top / SCALE, right / SCALE, bottom / SCALE, left / SCALE)
                }
                Err(e) => {
                    log::error!("Error getting bar sizes: {e:?}");
                    (0.0, 0.0, 0.0, 0.0)
                }
            });
        *INSETS
    }
    #[cfg(not(target_os = "android"))]
    (0.0, 0.0, 0.0, 0.0)
}

#[derive(PartialEq)]
pub struct AppLayout;
impl Component for AppLayout {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();

        let insets = bar_insets();

        // Whether the log was just copied, or failed to.
        let copied = use_state(|| None::<bool>);
        // Whether the copied log's privacy warning is open.
        let copy_warning = use_state(|| false);

        let radio = use_radio(DataChannel::NoticesUpdate);
        let (disruption, unread) = {
            let data = radio.read();
            let notices = data.notices.as_deref().unwrap_or_default();
            (
                notices.iter().any(Notice::is_current_disruption),
                notices.iter().filter(|notice| !notice.read).count(),
            )
        };

        let shown_log = radio.slice(DataChannel::ShownLogUpdate, |s| &s.shown_log);

        let route = RouterContext::get().current::<Route>();
        let on_logs = route == Route::Logs;
        // Opened from the More tab or its pages and left with the back arrow.
        let on_subpage = on_logs
            || matches!(
                route,
                Route::Settings
                    | Route::About
                    | Route::Licences
                    | Route::WhatsNew
                    | Route::CustomLocation
            );
        let title = match route {
            Route::Timetable => tr!("timetable"),
            Route::Favourites => tr!("favourites"),
            Route::Search => tr!("search"),
            Route::Notices => tr!("announcements"),
            Route::More => tr!("more"),
            Route::Settings => tr!("settings"),
            Route::About => tr!("about"),
            Route::Licences => tr!("licences"),
            Route::WhatsNew => tr!("whats-new"),
            Route::CustomLocation => tr!("custom-location"),
            Route::Logs => tr!("logs"),
        };

        use_back_handler(on_logs && *copy_warning.read(), move || {
            let mut copy_warning = copy_warning;
            copy_warning.set(false);
        });
        let start_page = radio.slice(DataChannel::SettingsUpdate, |s| &s.settings.start_page);
        let on_back = {
            let route = route.clone();
            move || {
                let start = Route::from(*start_page.peek());
                if close_on_back() {
                    log::info!("Back: closed what was open");
                } else if on_subpage {
                    close_page();
                } else if route != start {
                    log::info!("Back: to the start page");
                    RouterContext::get().replace(start);
                } else {
                    log::info!("Back: leaving the app");
                    leave_app();
                }
            }
        };

        let (background_color, title_color) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Secondary),
                theme.color(ColorRole::TextSecondary),
            )
        };

        rect()
            .padding(insets)
            .expanded()
            .content(Content::Flex)
            .background(background_color)
            // Android's back button and gesture.
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::BrowserBack) {
                    on_back();
                }
            })
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::px(50.0))
                    .direction(Direction::Horizontal)
                    .content(Content::Flex)
                    .cross_align(Alignment::Center)
                    .shadow(
                        Shadow::new()
                            .y(4.0)
                            .blur(4.0)
                            .color(Color::BLACK.with_a(64)),
                    )
                    // Back on the pages opened from More, and copy on the logs
                    // page. A side without a button stays empty so the title
                    // stays centred.
                    .child(bar_button(
                        on_subpage.then(|| SvgViewer::new(lucide::arrow_left())),
                        title_color,
                        close_page,
                    ))
                    .child(
                        rect().width(Size::flex(1.0)).center().child(
                            label()
                                .font_size(20.0)
                                .font_weight(FontWeight::MEDIUM)
                                .color(title_color)
                                .text(title),
                        ),
                    )
                    .child(bar_button(
                        on_logs.then(|| {
                            SvgViewer::new(match *copied.read() {
                                None => lucide::copy(),
                                Some(true) => lucide::check(),
                                Some(false) => lucide::x(),
                            })
                        }),
                        title_color,
                        move || copy_log(shown_log.peek().clone(), copied, copy_warning),
                    )),
            )
            // Over the page, above the bottom bar, one above the other. Only
            // the pages with the bottom bar show them. Elsewhere they are
            // hidden rather than removed, so they keep what they were doing,
            // such as a download, and come back as they were.
            .child(
                rect()
                    .position(Position::new_absolute().bottom(BOTTOM_BAR_HEIGHT).left(0.0))
                    .width(Size::Fill)
                    .layer(Layer::Relative(FLOATING_LAYER))
                    .opacity(if on_subpage { 0.0 } else { 1.0 })
                    .interactive(!on_subpage)
                    .child(RebuildPrompt)
                    .child(WhatsNewPrompt)
                    .map(update_prompt(), |el, prompt| el.child(prompt))
                    .child(OfflinePrompt),
            )
            .child(copy_warning_popup(on_logs, copy_warning))
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::flex(1.0))
                    .child(Outlet::<Route>::new()),
            )
            .maybe_child((!on_subpage).then(|| {
                rect()
                    .width(Size::Fill)
                    .height(Size::px(BOTTOM_BAR_HEIGHT))
                    .direction(Direction::Horizontal)
                    .content(Content::Flex)
                    .shadow(
                        Shadow::new()
                            .y(-4.0)
                            .blur(4.0)
                            .color(Color::BLACK.with_a(64)),
                    )
                    .child(tab(
                        lucide::map_pin(),
                        tr!("nearby"),
                        Route::Timetable,
                        &route,
                        title_color,
                        0,
                        None,
                    ))
                    .child(tab(
                        lucide::star(),
                        tr!("favourites"),
                        Route::Favourites,
                        &route,
                        title_color,
                        0,
                        None,
                    ))
                    .child(tab(
                        lucide::search(),
                        tr!("search"),
                        Route::Search,
                        &route,
                        title_color,
                        0,
                        None,
                    ))
                    // While a disruption is on, the bell becomes a red
                    // warning triangle.
                    .child(tab(
                        if disruption {
                            lucide::triangle_alert()
                        } else {
                            lucide::bell()
                        },
                        tr!("notices"),
                        Route::Notices,
                        &route,
                        title_color,
                        unread,
                        disruption.then_some(DISRUPTION_COLOR),
                    ))
                    .child(tab(
                        lucide::ellipsis(),
                        tr!("more"),
                        Route::More,
                        &route,
                        title_color,
                        0,
                        None,
                    ))
                    .into_element()
            }))
    }
}

/// Goes back from a page opened from the More tab.
fn close_page() {
    let router = RouterContext::get();
    log::info!("Closed {}", router.current::<Route>());
    router.go_back();
}

/// Puts the app in the background, as the home button does, so it is still
/// there on return. Only Android has a back button to do it with.
fn leave_app() {
    #[cfg(target_os = "android")]
    if let Err(e) = crate::utils::jni_utils::leave_app_android() {
        log::error!("Could not leave the app: {e}");
    }
}

/// How long the copy button shows how it went.
const COPIED_SHOWN: Duration = Duration::from_secs(2);

/// Copies what the logs page shows of `session` to the clipboard, and shows how it went in
/// `copied` for a moment. Once copied, opens `warning`.
fn copy_log(session: Option<PathBuf>, mut copied: State<Option<bool>>, mut warning: State<bool>) {
    spawn(async move {
        let result =
            match blocking::unblock(move || log_file::read_tail(session.as_deref(), SHOWN_BYTES))
                .await
            {
                Ok(text) => Clipboard::set_text(text).await.map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
        match &result {
            Ok(()) => log::info!("Copied the log"),
            Err(e) => log::error!("Could not copy the log: {e}"),
        }
        copied.set(Some(result.is_ok()));
        warning.set(result.is_ok());
        smol::Timer::after(COPIED_SHOWN).await;
        copied.set(None);
    });
}

/// Says that the log just copied shows where the user was, in the middle of
/// the logs page, clear of the prompts at the bottom. Closed by its button or
/// by tapping outside it.
fn copy_warning_popup(on_logs: bool, mut open: State<bool>) -> Popup {
    Popup::new()
        .width(Size::px(320.0))
        .max_width(Size::window_percent(90.0))
        .padding(12.0)
        .spacing(10.0)
        .background(Color::WHITE)
        .color(Color::BLACK)
        .on_close_request(move |_| open.set(false))
        .maybe(on_logs && *open.read(), |popup| {
            popup
                .child(
                    label()
                        .font_size(16.0)
                        .font_weight(FontWeight::MEDIUM)
                        .text(tr!("log-copied")),
                )
                .child(paragraph().font_size(14.0).span(tr!("log-copied-details")))
                .child(
                    rect()
                        .width(Size::Fill)
                        .horizontal()
                        .main_align(Alignment::End)
                        .child(prompt_button(tr!("ok"), None, move || {
                            let mut open = open;
                            open.set(false);
                        })),
                )
        })
}

/// Above the cards and their shadows, for the prompts over the page.
const FLOATING_LAYER: i16 = 64;

pub(crate) const BOTTOM_BAR_HEIGHT: f32 = 56.0;

/// Alpha of an inactive tab's icon and label.
const INACTIVE_TAB_ALPHA: u8 = 150;

/// One tab of the bottom bar: switches to `target` in place, so the tabs
/// don't stack up history.
fn tab(
    icon: Bytes,
    name: String,
    target: Route,
    current: &Route,
    color: Color,
    badge: usize,
    icon_color: Option<Color>,
) -> Element {
    let active = *current == target;
    let color = if active {
        color
    } else {
        color.with_a(INACTIVE_TAB_ALPHA)
    };
    let alert = icon_color.is_some();
    let icon_color = icon_color.unwrap_or(color);
    rect()
        .width(Size::flex(1.0))
        .height(Size::Fill)
        .center()
        .spacing(2.0)
        .on_press(move |_| {
            if !active {
                log::info!("Switched to {target}");
                RouterContext::get().replace(target.clone());
            }
        })
        .child(
            rect()
                .width(Size::px(24.0))
                .height(Size::px(24.0))
                .child(
                    SvgViewer::new(icon)
                        .color(icon_color)
                        .maybe(active, |icon| icon.stroke_width(2.5))
                        // A warning icon is drawn bold, active or not.
                        .maybe(alert, |icon| icon.stroke_width(2.5))
                        .width(Size::Fill)
                        .height(Size::Fill),
                )
                .maybe_child((badge > 0).then(|| count_badge(badge))),
        )
        .child(
            label()
                // Fits the longest name, in Russian, on a 320 px wide screen.
                .font_size(11.5)
                .max_lines(1)
                .font_weight(if active {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .color(color)
                .text(name),
        )
        .into_element()
}

/// Colour of the unread count, the site's warning red.
const BADGE_COLOR: Color = DISRUPTION_COLOR;

/// A count over the top right corner of a tab's icon.
fn count_badge(count: usize) -> Element {
    rect()
        .position(Position::new_absolute().top(-5.0).right(-9.0))
        .min_width(Size::px(16.0))
        .height(Size::px(16.0))
        .padding((0.0, 4.0))
        .center()
        .corner_radius(8.0)
        .background(BADGE_COLOR)
        .child(
            label()
                .font_size(10.0)
                .font_weight(FontWeight::BOLD)
                .color(Color::WHITE)
                .text(if count > 9 {
                    "9+".to_string()
                } else {
                    count.to_string()
                }),
        )
        .into_element()
}

/// A square button in the top bar, or an empty space of the same size.
fn bar_button(icon: Option<SvgViewer>, color: Color, on_press: impl Fn() + 'static) -> Element {
    let button = rect()
        .width(Size::px(50.0))
        .height(Size::px(50.0))
        .padding(13.0);
    match icon {
        Some(icon) => button
            .on_press(move |_| on_press())
            .child(icon.color(color).width(Size::Fill).height(Size::Fill))
            .into_element(),
        None => button.into_element(),
    }
}
