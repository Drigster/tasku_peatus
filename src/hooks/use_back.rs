use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use freya::prelude::*;

/// What closes on a back press, and the id it was added with.
type Handler = (u64, Rc<dyn Fn()>);

thread_local! {
    /// The open sheets and popups, the last opened last.
    static HANDLERS: RefCell<Vec<Handler>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
}

/// While `active`, a back press runs `on_back` instead of leaving the page.
/// The last one to become active goes first. Only the `on_back` of the first
/// render is used.
pub fn use_back_handler(active: bool, on_back: impl Fn() + 'static) {
    let id = use_hook(|| NEXT_ID.replace(NEXT_ID.get() + 1));
    let on_back: Rc<dyn Fn()> = Rc::new(on_back);
    use_side_effect_with_deps(&active, move |active| {
        remove(id);
        if *active {
            HANDLERS.with_borrow_mut(|handlers| handlers.push((id, on_back.clone())));
        }
    });
    use_drop(move || remove(id));
}

fn remove(id: u64) {
    HANDLERS.with_borrow_mut(|handlers| handlers.retain(|(other, _)| *other != id));
}

/// Closes the last sheet or popup opened. Returns whether there was one.
pub fn close_on_back() -> bool {
    // Not borrowed while it runs: it may open or close another.
    let last = HANDLERS.with_borrow(|handlers| handlers.last().map(|(_, run)| run.clone()));
    match last {
        Some(run) => {
            run();
            true
        }
        None => false,
    }
}
