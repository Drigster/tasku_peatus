mod app;
mod components;
mod hooks;
mod launch_config;
mod layouts;
mod location;
mod pages;
#[cfg(test)]
mod test_fixtures;
mod utils;

use freya::prelude::launch;

use crate::launch_config::build_launch_config;

#[allow(dead_code)]
fn main() {
    // `RUST_LOG` still decides what reaches the terminal; the app's log file
    // and logs page get info and up regardless.
    let terminal = env_logger::Builder::from_default_env().build();
    let filter = terminal.filter();
    crate::utils::log_file::init(Box::new(terminal), filter);
    log::info!("App started, version {}", env!("CARGO_PKG_VERSION"));

    launch(build_launch_config());
}
