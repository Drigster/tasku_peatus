use freya::{prelude::*, router::Outlet};

use crate::app::Route;

#[derive(PartialEq)]
pub struct AppLayout;
impl Component for AppLayout {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();

        // Space taken by system bars, notches and the home indicator, as
        // (top, right, bottom, left) in logical pixels. The insets don't change
        // per frame, so they are resolved once rather than on every render.
        let insets: State<(f32, f32, f32, f32)> = use_state(initial_insets);

        #[cfg(target_os = "ios")]
        use_hook(move || watch_ios_safe_area(insets));

        let insets = *insets.read();

        let (background_color, title_color) = {
            let theme = theme.read();
            (theme.colors.secondary, theme.colors.text_secondary)
        };

        rect()
            .padding(insets)
            .expanded()
            .background(background_color)
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::px(50.0))
                    .center()
                    .shadow(
                        Shadow::new()
                            .y(4.0)
                            .blur(4.0)
                            .color(Color::BLACK.with_a(64)),
                    )
                    .child(
                        label()
                            .font_size(20.0)
                            .font_weight(FontWeight::MEDIUM)
                            .color(title_color)
                            .text("Timetable"),
                    ),
            )
            .child(Outlet::<Route>::new())
    }
}

/// Insets known before the first frame.
///
/// On Android this is a full JNI round trip (attach thread, load class by name,
/// static call). `getBarSizes` reports physical pixels, which are converted with
/// a fixed scale factor. iOS starts at zero and fills in later, see
/// [`watch_ios_safe_area`].
fn initial_insets() -> (f32, f32, f32, f32) {
    #[cfg(target_os = "android")]
    {
        const ANDROID_SCALE: f32 = 2.625;
        match crate::utils::jni_utils::get_bar_sizes() {
            Ok((top, right, bottom, left)) => (
                top / ANDROID_SCALE,
                right / ANDROID_SCALE,
                bottom / ANDROID_SCALE,
                left / ANDROID_SCALE,
            ),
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
}

/// Reads the window's safe area until UIKit reports it.
///
/// UIKit lays out the root view after the first frames, so the safe area reads
/// as zero at startup, and winit sends no event when it changes. Every iPhone
/// has a status bar inset in portrait (the only orientation `Info.plist`
/// allows), so polling stops once the top inset is non-zero.
#[cfg(target_os = "ios")]
fn watch_ios_safe_area(mut insets: State<(f32, f32, f32, f32)>) {
    use std::time::Duration;

    const ATTEMPTS: usize = 30;
    const INTERVAL: Duration = Duration::from_millis(100);

    let window_id = Platform::window_id();

    spawn(async move {
        for _ in 0..ATTEMPTS {
            let (tx, rx) = futures_channel::oneshot::channel();
            Platform::get().with_window(window_id, move |window| {
                let scale = window.scale_factor();
                let area = window.safe_area();
                let logical = |px: u32| (px as f64 / scale) as f32;
                let _ = tx.send((
                    logical(area.top),
                    logical(area.right),
                    logical(area.bottom),
                    logical(area.left),
                ));
            });

            if let Ok(area) = rx.await {
                insets.set_if_modified(area);
                if area.0 > 0.0 {
                    log::debug!("iOS safe area: {area:?}");
                    return;
                }
            }

            smol::Timer::after(INTERVAL).await;
        }
        log::warn!("iOS safe area still empty after {ATTEMPTS} attempts");
    });
}
