use std::borrow::Cow;

use freya::{
    animation::{AnimNum, Ease, OnChange, OnCreation, use_animation_with_dependencies},
    prelude::*,
};

use crate::{hooks::use_back_handler, layouts::bar_insets};

/// How far the sheet has to be dragged down to close when let go.
const CLOSE_DRAG: f32 = 60.0;

/// How dark the page behind an open sheet gets.
const BACKDROP_ALPHA: f32 = 150.0;

/// Stands in for the sheet's height until it has been laid out once, so its
/// first frame is below the screen.
const UNKNOWN_HEIGHT: f32 = 2000.0;

/// A panel that slides up from the bottom edge, over the page. Closed by
/// tapping outside it, by dragging its top down or with the back button; whoever shows it closes it
/// in `on_close`.
///
/// Always render it, and keep its content while it is closed: it is still
/// visible while it slides away.
#[derive(PartialEq)]
pub struct BottomSheet {
    open: bool,
    icon: Bytes,
    title: Cow<'static, str>,
    content: Element,
    on_close: EventHandler<()>,
}

impl BottomSheet {
    pub fn new(
        open: bool,
        icon: Bytes,
        title: impl Into<Cow<'static, str>>,
        content: impl IntoElement,
        on_close: impl Into<EventHandler<()>>,
    ) -> Self {
        Self {
            open,
            icon,
            title: title.into(),
            content: content.into_element(),
            on_close: on_close.into(),
        }
    }
}

impl Component for BottomSheet {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut height = use_state(|| UNKNOWN_HEIGHT);
        // Where a drag of the top started, and how far down it is.
        let mut drag_start = use_state(|| None::<f32>);
        let mut dragged = use_state(|| 0.0_f32);

        use_back_handler(self.open, {
            let on_close = self.on_close.clone();
            move || on_close.call(())
        });

        let animation = use_animation_with_dependencies(&self.open, |conf, open| {
            conf.on_creation(OnCreation::Finish);
            conf.on_change(OnChange::Rerun);
            let shown = if *open { (0.0, 1.0) } else { (1.0, 0.0) };
            AnimNum::new(shown.0, shown.1).time(200).ease(Ease::Out)
        });
        use_side_effect_with_deps(&self.open, move |open| {
            if *open {
                dragged.set_if_modified(0.0);
            }
        });

        let shown = animation.get().value();
        if !self.open && shown == 0.0 {
            return rect().into_element();
        }

        // Closing from a drag goes on from where the sheet was let go.
        let offset = ((1.0 - shown) * *height.read()).max(*dragged.read());
        let visible = (1.0 - offset / *height.read()).clamp(0.0, 1.0);

        let (background, color) = {
            let theme = theme.read();
            (
                theme.color(ColorRole::Secondary),
                theme.color(ColorRole::TextSecondary),
            )
        };
        let (_, _, bottom_inset, _) = bar_insets();
        let close = {
            let on_close = self.on_close.clone();
            move || on_close.call(())
        };

        let top = rect()
            .width(Size::Fill)
            .on_pointer_down(move |e: Event<PointerEventData>| {
                if e.data().is_primary() {
                    drag_start.set(Some(e.global_location().y as f32));
                }
            })
            .child(
                rect()
                    .width(Size::Fill)
                    .padding((10.0, 0.0, 2.0, 0.0))
                    .center()
                    .child(
                        rect()
                            .width(Size::px(40.0))
                            .height(Size::px(4.0))
                            .corner_radius(2.0)
                            .background(color.with_a(150)),
                    ),
            )
            .child(
                rect()
                    .width(Size::Fill)
                    .height(Size::px(46.0))
                    .padding((0.0, 14.0))
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(12.0)
                    .child(
                        SvgViewer::new(self.icon.clone())
                            .color(color)
                            .width(Size::px(22.0))
                            .height(Size::px(22.0)),
                    )
                    .child(
                        label()
                            .font_size(20.0)
                            .font_weight(FontWeight::BOLD)
                            .max_lines(1)
                            .text(self.title.clone()),
                    ),
            );

        rect()
            .layer(Layer::Overlay)
            .position(Position::new_global())
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                let start = *drag_start.peek();
                if let Some(start) = start {
                    dragged.set((e.global_location().y as f32 - start).max(0.0));
                }
            })
            .on_global_pointer_up({
                let close = close.clone();
                move |_: Event<PointerEventData>| {
                    if drag_start.peek().is_none() {
                        return;
                    }
                    drag_start.set(None);
                    if *dragged.peek() >= CLOSE_DRAG {
                        close();
                    } else {
                        dragged.set_if_modified(0.0);
                    }
                }
            })
            .on_global_key_down({
                let close = close.clone();
                move |e: Event<KeyboardEventData>| {
                    if e.key == Key::Named(NamedKey::Escape) {
                        close();
                    }
                }
            })
            .child(
                full_screen()
                    .background(Color::BLACK.with_a((BACKDROP_ALPHA * visible) as u8))
                    .on_press(move |_| close()),
            )
            .child(
                full_screen()
                    .main_align(Alignment::End)
                    .offset_y(offset)
                    .child(
                        rect()
                            .width(Size::Fill)
                            .corner_radius((18.0, 18.0, 0.0, 0.0))
                            .background(background)
                            .color(color)
                            // The sheet goes on behind the navigation bar.
                            .padding((0.0, 8.0, 14.0 + bottom_inset, 8.0))
                            .spacing(4.0)
                            .on_sized(move |e: Event<SizedEventData>| {
                                height.set_if_modified(e.area.height());
                            })
                            .child(top)
                            .child(self.content.clone()),
                    ),
            )
            .into_element()
    }
}

fn full_screen() -> Rect {
    rect()
        .position(Position::new_global().top(0.0).left(0.0))
        .width(Size::window_percent(100.0))
        .height(Size::window_percent(100.0))
}
