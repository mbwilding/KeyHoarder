//! Firmware Update: what is running, and installing an image through the loader.

use crate::app::{FirmwareStatus, Flash, State};
use crate::ui::components::{controls, surface};
use crate::ui::theme::{self, Palette};
use dygma_neuron_loader::Stage;
use firmware_installer::dygma::halves;
use rune::{El, col, row, text};

const LATEST: &str = "Get latest firmware";
const FILE: &str = "Choose a file";
const HALVES: &str = "Update halves only";
const RIGHT_KEY: &str = "Tap the top right key on the right half.";
const CONNECT_HINT: &str =
    "Select your Neuron in the browser to continue. Keep only this keyboard connected.";

fn stage(stage: Stage) -> &'static str {
    match stage {
        Stage::Loader => "Checking your keyboard",
        Stage::Radio => "Checking compatibility",
        Stage::Erase => "Preparing the update",
        Stage::Write => "Installing firmware",
        Stage::Verify => "Checking the installation",
        Stage::Start => "Restarting your keyboard",
    }
}

fn half(side: halves::Side, step: halves::Step) -> (String, usize, usize) {
    use halves::{Side, Step};
    let name = if side == Side::Left { "left" } else { "right" };
    let (words, done, total) = match step {
        Step::Checking => ("Checking", 0, 1),
        Step::Writing { done, total } => ("Updating", done, total),
        Step::Verifying => ("Verifying", 1, 1),
        Step::Current | Step::Updated => ("Finished", 1, 1),
    };
    let percent = match step {
        Step::Writing { done, total } => format!(" · {}%", done * 100 / total.max(1)),
        _ => String::new(),
    };
    (format!("{words} the {name} half{percent}"), done, total)
}

fn bar(p: &Palette, done: usize, total: usize) -> El {
    surface::progress_bar(p, done, total).key("flash-progress")
}

fn actions() -> El {
    if crate::ui::room() < 430. {
        col().w_full()
    } else {
        row().flex_wrap()
    }
    .gap(10.)
}

fn update(s: &State, p: &Palette) -> El {
    let note = |words: &str| surface::note(p, words.to_owned());
    if s.dfu_target().is_some() {
        let ready =
            !s.flash.busy() && !s.saving && !s.discarding && s.ready().is_some_and(|kb| !kb.dirty);
        return col()
            .gap(12.)
            .child(note(if ready {
                "The USB update preserves your saved settings. Reconnect after the keyboard restarts."
            } else {
                "Save or discard your changes before updating the firmware."
            }))
            .child(row().child(controls::primary(
                p,
                "firmware-dfu",
                "Continue to USB update",
                ready,
                State::open_dfu,
            )));
    }
    let instructions = s.ready().and_then(|kb| kb.layout).map(|board| {
        if s.confirm_on_right() {
            RIGHT_KEY
        } else {
            board.flash_instructions
        }
    });
    if !s.supports_flash() && !s.flash.busy() {
        return match instructions {
            None => match &s.flash {
                Flash::Failed(why) => surface::alert(p, "Update failed", why).key("flash-failed"),
                _ => note("Connect a supported keyboard to install firmware."),
            },
            Some(words) => col()
                .gap(8.0)
                .child(note("Use an external tool to install the firmware."))
                .child(note(words).key("flash-instructions")),
        };
    }
    let mut card = col().gap(12.);
    let clean = !s.saving && !s.discarding && s.ready().is_some_and(|kb| !kb.dirty);
    match &s.flash {
        Flash::Done => card
            .child(
                text("Firmware updated.")
                    .key("flash-done")
                    .font(theme::STRONG)
                    .color(p.good),
            )
            .child(row().child(controls::primary(
                p,
                "flash-back",
                "Back to keyboard",
                true,
                |s| s.go(crate::app::Page::Layout),
            ))),
        Flash::Idle | Flash::Failed(_) => {
            if let Flash::Failed(why) = &s.flash {
                card = card.child(surface::alert(p, "Update failed", why).key("flash-failed"));
            }
            if !clean {
                return card.child(note("Save or discard your changes before updating."));
            }
            let online = firmware_installer::Package::hosted();
            let mut actions = actions();
            if online {
                actions = actions.child(controls::primary(
                    p,
                    "firmware-hosted",
                    LATEST,
                    true,
                    State::hosted_update,
                ));
                actions = actions.child(controls::outline(
                    p,
                    "firmware-halves",
                    HALVES,
                    true,
                    State::hosted_halves,
                ));
            }
            card.child(note(
                "The Neuron updates first, then both halves. Your saved layout stays on the keyboard.",
            ))
            .child(
                note("You’ll confirm on the keyboard before installation starts.")
                    .key("flash-instructions"),
            )
            .child(
                actions.child(
                    controls::button(p, "firmware-choose", FILE, true, !online)
                        .on_press(State::open_firmware),
                ),
            )
        }
        Flash::Downloading => card.child(note("Downloading and checking firmware…")),
        Flash::Confirm => {
            if let Some(file) = &s.firmware {
                card = card.child(
                    text(&file.name)
                        .key("firmware-file")
                        .font(theme::STRONG)
                        .color(p.text)
                        .wrap()
                        .w_full(),
                );
            }
            card = card.child(note(if clean && s.updating_halves() {
                "Keep both halves cabled. Typing will pause for about a minute."
            } else if clean {
                "Keep your keyboard connected. Typing will pause while the Neuron updates."
            } else {
                "Save or discard your changes before updating."
            }));
            if let Some(words) = instructions {
                card = card.child(
                    note(&format!("Wait for the prompt. {words}")).key("flash-instructions"),
                );
            }
            card.child(
                row()
                    .gap(10.)
                    .flex_wrap()
                    .child(controls::primary(
                        p,
                        "firmware-confirm",
                        "Install now",
                        s.can_flash(),
                        State::start_flash,
                    ))
                    .child(controls::outline(
                        p,
                        "firmware-cancel",
                        "Cancel",
                        true,
                        State::cancel_flash,
                    )),
            )
        }
        Flash::Key => card.child(
            text(format!(
                "{} You have 30 seconds.",
                instructions.unwrap_or("Confirm on the keyboard.")
            ))
            .key("flash-key")
            .font(theme::BIG)
            .color(p.text)
            .wrap()
            .w_full(),
        ),
        Flash::Entering => card.child(note("Connecting to your Neuron… Keep USB connected.")),
        Flash::Port { error, .. } => {
            if let Some(why) = error {
                card = card.child(surface::alert(p, "Couldn’t connect", why));
            }
            let card = card.child(note(CONNECT_HINT));
            #[cfg(target_arch = "wasm32")]
            let card = card.child(row().child(controls::primary(
                p,
                "flash-port",
                "Connect Neuron",
                true,
                State::choose_loader_port,
            )));
            card
        }
        Flash::Running {
            stage: now,
            done,
            total,
        } => {
            let label = if *now == Stage::Write && *total > 0 {
                format!("{} · {}%", stage(*now), done * 100 / total)
            } else {
                stage(*now).to_owned()
            };
            card.child(
                text(label)
                    .key("flash-stage")
                    .font(theme::STRONG)
                    .color(p.text)
                    .wrap()
                    .w_full(),
            )
            .child(bar(p, *done, *total))
            .child(note("Keep USB connected until the update finishes."))
        }
        Flash::Halves { side, step } => {
            let (label, done, total) = half(*side, *step);
            card.child(
                text(label)
                    .key("flash-stage")
                    .font(theme::STRONG)
                    .color(p.text)
                    .wrap()
                    .w_full(),
            )
            .child(bar(p, done, total))
            .child(note("Keep both halves cabled until the update finishes."))
        }
        Flash::Restarting => card.child(note("Your keyboard is restarting. Keep USB connected.")),
    }
}

fn status(p: &Palette, status: &FirmwareStatus) -> Option<El> {
    let (message, ink) = match status {
        FirmwareStatus::Unavailable => return None,
        FirmwareStatus::Checking => ("Checking for updates…".into(), p.muted),
        FirmwareStatus::Current => ("Up to date".into(), p.good),
        FirmwareStatus::Update(version) => (format!("Update available · {version}"), p.accent_soft),
        FirmwareStatus::Newer(version) => {
            (format!("Installed version is newer than {version}"), p.soft)
        }
        FirmwareStatus::Unknown(version) => (format!("Available version {version}"), p.soft),
        FirmwareStatus::Failed => {
            return Some(
                row()
                    .items_center()
                    .gap(8.)
                    .flex_wrap()
                    .child(surface::note(p, "Could not check for updates.").color(p.warn))
                    .child(controls::outline(
                        p,
                        "retry-update",
                        "Retry",
                        true,
                        State::check_firmware,
                    )),
            );
        }
    };
    Some(
        text(message)
            .key("firmware-status")
            .font(theme::STRONG)
            .color(ink)
            .wrap()
            .w_full(),
    )
}

pub fn view(s: &State, p: &Palette) -> El {
    let running = s.ready().map(|kb| {
        surface::card(
            p,
            if s.focus_target().is_some() {
                "Installed Neuron firmware"
            } else {
                "Installed firmware"
            },
            col()
                .gap(6.0)
                .child(
                    text(format!("Version {}", kb.device.version))
                        .key("firmware-version")
                        .font(theme::BIG)
                        .color(p.text),
                )
                .children(status(p, &kb.firmware_status)),
        )
    });
    super::scrolling(
        p,
        "page-body",
        col()
            .gap(16.0)
            .max_w(760.0)
            .children(running)
            .child(surface::card(p, "Update", update(s, p))),
    )
}

mod install;
pub use install::first_install;
