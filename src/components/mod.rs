mod stop;
pub use stop::*;
mod departure;
pub use departure::*;
mod bottom_sheet;
pub use bottom_sheet::*;
mod card;
pub(crate) use card::*;
mod input_keys;
pub use input_keys::*;
mod list;
pub use list::*;
mod loader;
pub use loader::*;
mod trip_stops;
pub use trip_stops::*;
mod search_result;
pub use search_result::*;
mod rebuild_prompt;
pub use rebuild_prompt::*;
mod whats_new_prompt;
pub use whats_new_prompt::*;
#[cfg(feature = "self-update")]
mod update_prompt;

/// The prompt that offers a newer version, in builds that check for one.
pub fn update_prompt() -> Option<freya::prelude::Element> {
    #[cfg(feature = "self-update")]
    {
        use freya::prelude::IntoElement;
        Some(update_prompt::UpdatePrompt.into_element())
    }
    #[cfg(not(feature = "self-update"))]
    {
        None
    }
}
mod offline_prompt;
pub use offline_prompt::*;
