mod app;
mod components;
mod hooks;
mod launch_config;
mod layouts;
mod location;
mod pages;
mod utils;

use freya::prelude::launch;

use crate::launch_config::build_launch_config;

/// Entry point on desktop, Sailfish OS and iOS. Android starts from
/// `android_main` in `lib.rs` instead.
#[allow(dead_code)]
fn main() {
    env_logger::init();

    let config = build_launch_config();

    // Native soft keyboard and IME for text inputs. On iOS freya-winit also
    // ignores the window size and opens the window fullscreen.
    #[cfg(target_os = "ios")]
    let config = config.with_plugin(freya::ios::IosPlugin::default());

    launch(config);
}
