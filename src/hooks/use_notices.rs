use freya::{prelude::*, radio::Radio};

use crate::{
    launch_config::{Data, DataChannel},
    utils::notices,
};

/// Loads the notices once at startup, so the Notices tab can show how many
/// are unread before it's opened. The tab loads them again when opened.
pub fn use_notices(radio: &Radio<Data, DataChannel>) {
    let mut loaded = radio.slice_mut(DataChannel::NoticesUpdate, |s| &mut s.notices);
    let mut offline = radio.slice_mut(DataChannel::OfflineUpdate, |s| &mut s.offline);

    use_hook(|| {
        spawn(async move {
            match blocking::unblock(notices::load).await {
                Ok(found) => {
                    offline.set_if_modified(found.saved_at.is_some());
                    loaded.set(Some(found.notices));
                }
                Err(e) => {
                    log::warn!("Could not load the notices at startup: {e}");
                    offline.set_if_modified(true);
                }
            }
        });
    });
}
