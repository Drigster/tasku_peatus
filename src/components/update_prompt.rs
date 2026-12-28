use std::path::PathBuf;

use freya::{prelude::*, radio::use_radio};

use crate::{
    components::{card_shadow, prompt_button},
    launch_config::DataChannel,
    utils::{
        language::tr,
        update::{self, Release},
    },
};

/// How far the update the prompt offers has got.
#[derive(Clone, PartialEq)]
enum Stage {
    /// Found, and nothing done about it yet.
    Offered,
    /// Being downloaded, with the percentage received so far.
    Downloading(u8),
    /// Being handed to Android again, after the user closed its prompt.
    HandingOver,
    /// Downloaded and handed to Android, which asks the user to confirm.
    Confirming(PathBuf),
    /// Confirmed, and being installed. The new version then replaces the app.
    /// Android reports it; other platforms never install.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Installing,
    DownloadFailed,
    InstallFailed,
}

/// Offers the newer release found on GitHub at startup. On Android, updating
/// downloads and installs it; elsewhere, the button opens the release page.
/// Dismissing it hides it until the next launch.
#[derive(PartialEq)]
pub struct UpdatePrompt;
impl Component for UpdatePrompt {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut release = use_state::<Option<Release>>(|| None);
        let stage = use_state(|| Stage::Offered);
        let dismissed = use_state(|| false);
        let secondary = theme.read().color(ColorRole::Secondary);

        let radio = use_radio(DataChannel::SettingsUpdate);
        use_hook(move || {
            // Only at startup, so switching it on takes effect next time.
            if !radio.read().settings.check_updates {
                return;
            }
            spawn(async move {
                match blocking::unblock(update::latest_release).await {
                    Ok(Some(found)) => {
                        log::info!("Version {} is available", found.version);
                        release.set(Some(found));
                    }
                    Ok(None) => {}
                    Err(e) => log::warn!("Could not check for updates: {e}"),
                }
            });
        });
        #[cfg(target_os = "android")]
        use_hook(move || listen_for_install_events(stage));

        let shown = release.read().clone().filter(|_| !*dismissed.read());

        rect().width(Size::Fill).map(shown, |el, release| {
            let current = stage.read().clone();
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
                            .text(tr!("update-available")),
                    )
                    .child(
                        paragraph()
                            .font_size(14.0)
                            .span(details(&release, &current)),
                    )
                    .map(
                        match current {
                            Stage::Downloading(percent) => Some(percent),
                            _ => None,
                        },
                        |el, percent| el.child(progress_bar(percent, secondary)),
                    )
                    .child(
                        rect()
                            .width(Size::Fill)
                            .horizontal()
                            .main_align(Alignment::End)
                            .spacing(8.0)
                            .children(buttons(&release, &current, stage, dismissed)),
                    ),
            )
        })
    }
}

/// Whether this build installs `release` itself.
fn installs(release: &Release) -> bool {
    update::installs_updates() && release.apk.is_some()
}

/// The text under the title.
fn details(release: &Release, stage: &Stage) -> String {
    let new = release.version.clone();
    match stage {
        Stage::Offered if installs(release) => tr!(
            "update-details-install",
            new: new,
            current: env!("CARGO_PKG_VERSION"),
        ),
        Stage::Offered => tr!(
            "update-details",
            new: new,
            current: env!("CARGO_PKG_VERSION"),
        ),
        Stage::Downloading(percent) => tr!("update-downloading", new: new, percent: *percent),
        Stage::HandingOver | Stage::Confirming(_) => tr!("update-confirm", new: new),
        Stage::Installing => tr!("update-installing", new: new),
        Stage::DownloadFailed => tr!("update-download-failed"),
        Stage::InstallFailed => tr!("update-install-failed"),
    }
}

/// The buttons for `stage`. None while downloading, handing over or installing,
/// so nothing can start twice.
fn buttons(
    release: &Release,
    stage: &Stage,
    stage_state: State<Stage>,
    dismissed: State<bool>,
) -> Vec<Element> {
    let later = || {
        prompt_button(tr!("later"), None, move || {
            let mut dismissed = dismissed;
            dismissed.set(true);
        })
    };
    let main = |text: String, action: Box<dyn Fn()>| {
        prompt_button(text, Some(Color::BLACK.with_a(30)), action)
    };
    let view_release = {
        let url = release.url.clone();
        move || {
            prompt_button(tr!("view-release"), None, move || {
                update::open_release_page(&url)
            })
        }
    };
    let download = {
        let release = release.clone();
        move || {
            let release = release.clone();
            Box::new(move || start_download(&release, stage_state)) as Box<dyn Fn()>
        }
    };

    match stage {
        Stage::Offered if installs(release) => vec![later(), main(tr!("update"), download())],
        Stage::Offered => {
            let url = release.url.clone();
            vec![
                later(),
                main(
                    tr!("view-release"),
                    Box::new(move || update::open_release_page(&url)),
                ),
            ]
        }
        Stage::Downloading(_) | Stage::HandingOver | Stage::Installing => Vec::new(),
        Stage::Confirming(path) => {
            let path = path.clone();
            vec![
                later(),
                main(
                    tr!("install"),
                    Box::new(move || {
                        let mut stage_state = stage_state;
                        stage_state.set(Stage::HandingOver);
                        hand_over(path.clone(), stage_state);
                    }),
                ),
            ]
        }
        Stage::DownloadFailed => vec![view_release(), main(tr!("try-again"), download())],
        Stage::InstallFailed => vec![later(), view_release()],
    }
}

/// A thin bar filled to `percent`.
fn progress_bar(percent: u8, color: Color) -> Element {
    rect()
        .width(Size::Fill)
        .height(Size::px(6.0))
        .corner_radius(3.0)
        .overflow(Overflow::Clip)
        .background(Color::BLACK.with_a(30))
        .child(
            rect()
                .width(Size::percent(f32::from(percent)))
                .height(Size::Fill)
                .background(color),
        )
        .into_element()
}

/// Downloads the release's APK, showing the progress, and then installs it.
fn start_download(release: &Release, mut stage: State<Stage>) {
    let Some(apk) = release.apk.clone() else {
        return;
    };
    let version = release.version.clone();
    stage.set(Stage::Downloading(0));
    log::info!("Downloading version {version}");

    let (progress_tx, mut progress_rx) = futures_channel::mpsc::unbounded::<u8>();
    spawn(async move {
        while let Some(percent) = smol::stream::StreamExt::next(&mut progress_rx).await {
            if matches!(*stage.peek(), Stage::Downloading(_)) {
                stage.set(Stage::Downloading(percent));
            }
        }
    });
    spawn(async move {
        let downloaded = blocking::unblock(move || {
            let mut last = None;
            update::download_apk(&apk, &version, |done, total| {
                // Only whole percents, so the page isn't redrawn for every
                // chunk received.
                let percent = (done * 100).checked_div(total).unwrap_or(0).min(100) as u8;
                if last != Some(percent) {
                    last = Some(percent);
                    let _ = progress_tx.unbounded_send(percent);
                }
            })
        })
        .await;
        match downloaded {
            Ok(path) => {
                log::info!("Downloaded the update to {}", path.display());
                hand_over(path, stage);
            }
            Err(e) => {
                log::error!("Could not download the update: {e}");
                stage.set(Stage::DownloadFailed);
            }
        }
    });
}

/// Hands the downloaded APK to Android, which asks the user to confirm.
fn hand_over(path: PathBuf, mut stage: State<Stage>) {
    spawn(async move {
        let handed = {
            let path = path.clone();
            blocking::unblock(move || update::install_apk(&path)).await
        };
        match handed {
            Ok(()) => stage.set(Stage::Confirming(path)),
            Err(e) => {
                log::error!("Could not install the update: {e}");
                stage.set(Stage::InstallFailed);
            }
        }
    });
}

/// Follows the installs handed to Android. A cancelled one can be started
/// again; a successful one replaces the app, so it has no event.
#[cfg(target_os = "android")]
fn listen_for_install_events(mut stage: State<Stage>) {
    let mut events = update::install_events();
    spawn(async move {
        while let Some(event) = smol::stream::StreamExt::next(&mut events).await {
            match event {
                update::InstallEvent::Installing => {
                    if matches!(*stage.peek(), Stage::Confirming(_)) {
                        stage.set(Stage::Installing);
                    }
                }
                // Still confirming: the Install button hands it over again.
                update::InstallEvent::Cancelled => {}
                update::InstallEvent::Failed(_) => stage.set(Stage::InstallFailed),
            }
        }
    });
}
