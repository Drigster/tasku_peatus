//! Card shadows, drawn behind every card.
//!
//! A shadow belongs to the element that casts it, so it is painted with that
//! element: when one card's layer is raised, its shadow lands on the cards
//! around it. Each card instead gets its shadow from a separate element
//! underneath it, and card bodies sit [`CARD_LAYER`] layers up, so every
//! shadow is behind every card.

use freya::prelude::*;

/// How far card bodies are raised above the shadows. Freya also adds a
/// layer per nesting level, so this has to beat the depth of anything
/// between the cards, the trip drawer's lines included.
pub(crate) const CARD_LAYER: i16 = 32;

/// The trip drawer's layer: above the shadows of the cards around it, below
/// the card it slides out from, with room for its own nesting in between.
pub(crate) const DRAWER_LAYER: i16 = 12;

/// The shadow every card casts.
pub(crate) fn card_shadow() -> Shadow {
    Shadow::new()
        .x(3.0)
        .y(3.0)
        .blur(6.0)
        .color(Color::BLACK.with_a(102))
}

/// An element that only casts a card's shadow. Place it first in a wrapper
/// around the card; it fills the wrapper.
pub(crate) fn shadow_behind(corner_radius: impl Into<CornerRadius>) -> Rect {
    rect()
        .position(Position::new_absolute().top(0.0).left(0.0))
        .width(Size::Fill)
        .height(Size::Fill)
        .corner_radius(corner_radius)
        .shadow(card_shadow())
}
