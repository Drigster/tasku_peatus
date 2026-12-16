use freya::{prelude::*, radio::use_radio};

use crate::{
    components::{card_shadow, prompt_button},
    launch_config::DataChannel,
    layouts::BOTTOM_BAR_HEIGHT,
    utils::{
        language::tr,
        update::{self, Release},
    },
};

/// Above the cards and their shadows, for the prompts over the page.
pub(crate) const FLOATING_LAYER: i16 = 64;

/// Offers the newer release found on GitHub at startup. Dismissing it hides
/// it until the next launch.
#[derive(PartialEq)]
pub struct UpdatePrompt;
impl Component for UpdatePrompt {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut release = use_state::<Option<Release>>(|| None);
        let dismissed = use_state(|| false);
        let secondary = theme.read().colors.secondary;

        let radio = use_radio(DataChannel::SettingsUpdate);
        use_hook(move || {
            // Only at startup, so switching it on takes effect next time.
            if !radio.read().settings.check_updates {
                return;
            }
            spawn(async move {
                match blocking::unblock(update::latest_release).await {
                    Ok(Some(found)) => {
                        log::info!("Version {} is available", found.version);
                        release.set(Some(found));
                    }
                    Ok(None) => {}
                    Err(e) => log::warn!("Could not check for updates: {e}"),
                }
            });
        });

        let shown = release.read().clone().filter(|_| !*dismissed.read());

        rect()
            .position(Position::new_absolute().bottom(BOTTOM_BAR_HEIGHT).left(0.0))
            .width(Size::Fill)
            .layer(Layer::Relative(FLOATING_LAYER))
            .map(shown, |el, release| {
                let url = release.url.clone();
                el.padding(8.0).child(
                    rect()
                        .width(Size::Fill)
                        .padding(12.0)
                        .spacing(10.0)
                        .corner_radius(6.0)
                        .background(Color::WHITE)
                        .border(Border::new().fill(secondary).width(2.0))
                        .shadow(card_shadow())
                        .color(Color::BLACK)
                        .child(
                            label()
                                .font_size(16.0)
                                .font_weight(FontWeight::MEDIUM)
                                .text(tr!("update-available")),
                        )
                        .child(paragraph().font_size(14.0).span(tr!(
                            "update-details",
                            new: release.version.to_string(),
                            current: env!("CARGO_PKG_VERSION"),
                        )))
                        .child(
                            rect()
                                .width(Size::Fill)
                                .horizontal()
                                .main_align(Alignment::End)
                                .spacing(8.0)
                                .child(prompt_button(tr!("later"), None, move || {
                                    let mut dismissed = dismissed;
                                    dismissed.set(true);
                                }))
                                .child(prompt_button(
                                    tr!("view-release"),
                                    Some(Color::BLACK.with_a(30)),
                                    move || update::open_release_page(&url),
                                )),
                        ),
                )
            })
    }
}
