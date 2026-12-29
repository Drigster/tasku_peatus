use freya::{prelude::*, radio::use_radio, router::RouterContext};

use crate::{
    app::Route,
    components::{card_shadow, prompt_button},
    launch_config::DataChannel,
    pages::change_settings,
    utils::{changelog::VERSION, language::tr},
};

/// Says the app was updated, with a way to see what's new. Shows after an
/// update until the user opens what's new or chooses later.
#[derive(PartialEq)]
pub struct WhatsNewPrompt;

impl Component for WhatsNewPrompt {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio(DataChannel::StateUpdate);
        let settings = radio.slice_mut(DataChannel::SettingsUpdate, |s| &mut s.settings);
        let secondary = use_theme().read().color(ColorRole::Secondary);

        // Notes the version, so the prompt doesn't come back.
        let done = move || {
            let mut radio = radio;
            radio.write().whats_new = false;
            change_settings(&settings, |s| s.seen_version = Some(VERSION.to_string()));
        };
        let later = done.clone();

        rect()
            .width(Size::Fill)
            .maybe(radio.read().whats_new, |el| {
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
                                .text(tr!("updated-to", version: VERSION)),
                        )
                        .child(paragraph().font_size(14.0).span(tr!("updated-details")))
                        .child(
                            rect()
                                .width(Size::Fill)
                                .horizontal()
                                .main_align(Alignment::End)
                                .spacing(8.0)
                                .child(prompt_button(tr!("later"), None, move || {
                                    log::info!("What's new: later");
                                    later();
                                }))
                                .child(prompt_button(
                                    tr!("whats-new"),
                                    Some(Color::BLACK.with_a(30)),
                                    move || {
                                        log::info!("What's new: opened from the prompt");
                                        done();
                                        RouterContext::get().push(Route::WhatsNew);
                                    },
                                )),
                        ),
                )
            })
    }
}
