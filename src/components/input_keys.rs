use freya::prelude::*;

/// Which keys a text field handles, for `Input::on_pre_key_down`. The same as
/// Freya's own for a field of one line, except that a back press goes on to
/// the page instead of being lost while the field has the focus.
pub fn input_keys(e: Event<KeyboardEventData>) -> bool {
    match &e.key {
        Key::Named(NamedKey::Enter | NamedKey::Escape | NamedKey::Shift) => true,
        Key::Named(NamedKey::Tab | NamedKey::BrowserBack) => false,
        _ => {
            e.stop_propagation();
            e.prevent_default();
            true
        }
    }
}
