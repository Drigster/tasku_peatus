use freya::{
    icons::lucide,
    prelude::*,
    router::{Outlet, RouterContext},
};

use crate::app::Route;

#[derive(PartialEq)]
pub struct AppLayout;
impl Component for AppLayout {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();

        // System bar insets don't change per frame, so resolve them once. On
        // Android this is a full JNI round trip (attach thread, load class by
        // name, static call) and must not run on every render.
        let offsets: (f32, f32, f32, f32) = use_hook(|| {
            #[cfg(target_os = "android")]
            {
                match crate::utils::jni_utils::get_bar_sizes() {
                    Ok(offsets) => offsets,
                    Err(e) => {
                        log::error!("Error getting bar sizes: {e:?}");
                        (0.0, 0.0, 0.0, 0.0)
                    }
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                (0.0, 0.0, 0.0, 0.0)
            }
        });

        let scale_factor: State<f32> = use_state(|| 2.625);
        let scale = *scale_factor.read();

        let on_logs = RouterContext::get().current::<Route>() == Route::Logs;

        let (background_color, title_color) = {
            let theme = theme.read();
            (theme.colors.secondary, theme.colors.text_secondary)
        };

        rect()
            .padding((
                offsets.0 / scale,
                offsets.1 / scale,
                offsets.2 / scale,
                offsets.3 / scale,
            ))
            .expanded()
            .background(background_color)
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
                    // Back on the left of the logs page, the logs button on
                    // the right of the timetable; the other side stays empty
                    // so the title stays centred.
                    .child(bar_button(
                        on_logs.then(|| SvgViewer::new(lucide::arrow_left())),
                        title_color,
                        || {
                            log::info!("Closed the logs page");
                            RouterContext::get().go_back();
                        },
                    ))
                    .child(
                        rect().width(Size::flex(1.0)).center().child(
                            label()
                                .font_size(20.0)
                                .font_weight(FontWeight::MEDIUM)
                                .color(title_color)
                                .text(if on_logs { "Logs" } else { "Timetable" }),
                        ),
                    )
                    .child(bar_button(
                        (!on_logs).then(|| SvgViewer::new(lucide::scroll_text())),
                        title_color,
                        || RouterContext::get().push(Route::Logs),
                    )),
            )
            .child(Outlet::<Route>::new())
    }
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
