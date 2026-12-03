#[cfg(target_os = "android")]
use winit::platform::android::activity::AndroidApp;

mod app;
#[cfg(test)]
mod bench;
mod components;
mod hooks;
mod launch_config;
mod layouts;
mod location;
mod pages;
#[cfg(test)]
mod test_fixtures;
mod utils;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(droid_app: AndroidApp) {
    use crate::launch_config::build_launch_config;
    use freya::android::AndroidPlugin;
    use freya::prelude::launch;
    use freya_winit::renderer::NativeEvent;
    use winit::{event_loop::EventLoop, platform::android::EventLoopBuilderExtAndroid};

    // Logcat as before; the app's log file and logs page get info and up.
    let logcat = android_logger::AndroidLogger::new(
        android_logger::Config::default()
            .with_tag("tasku_peatus")
            .with_max_level(log::LevelFilter::Debug)
            .with_filter(
                android_logger::FilterBuilder::new()
                    .parse("info,tasku_peatus=debug")
                    .build(),
            ),
    );
    crate::utils::log_file::init(Box::new(logcat), log::LevelFilter::Debug);
    log::info!("App started, version {}", env!("CARGO_PKG_VERSION"));

    let event_loop = EventLoop::<NativeEvent>::with_user_event()
        .with_android_app(droid_app.clone())
        .build()
        .expect("Failed to build event loop");

    let mut config = build_launch_config();

    config = config
        .with_event_loop(event_loop)
        .with_plugin(AndroidPlugin::new(droid_app));

    launch(config);
}
