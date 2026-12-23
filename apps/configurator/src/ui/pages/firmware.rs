//! Firmware Update: what is running, and installing an image through the loader.

use crate::app::{FirmwareStatus, Flash, State};
use crate::ui::components::{controls, surface};
use crate::ui::theme::{self, Palette};
use neuron_loader::Stage;
use rune::{El, col, el, row, text};

fn stage(stage: Stage) -> &'static str {
    match stage {
        Stage::Loader => "Checking the loader",
        Stage::Radio => "Checking the radio firmware",
        Stage::Erase => "Erasing",
        Stage::Write => "Writing",
        Stage::Verify => "Verifying",
        Stage::Start => "Starting",
    }
}

fn bar(p: &Palette, done: usize, total: usize) -> El {
    let fraction = if total == 0 {
        0.0
    } else {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    };
    el().key("flash-progress")
        .w_full()
        .h(8.0)
        .radius(4.0)
        .fill(p.line)
        .child(el().w_frac(fraction).h(8.0).radius(4.0).fill(p.accent))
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
    let instructions = s
        .ready()
        .and_then(|kb| kb.layout)
        .map(|board| board.flash_instructions);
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
    let chosen = match &s.firmware {
        Some(firmware) => text(format!(
            "{}: {} bytes, CRC32 {:08x}, erases up to {:#x}",
            firmware.name,
            firmware.image.bytes().len(),
            firmware.image.crc(),
            firmware.image.erase_end()
        ))
        .key("firmware-file")
        .font(theme::STRONG)
        .color(p.text)
        .wrap()
        .w_full(),
        None => note("No image chosen."),
    };
    let busy = s.flash.busy();
    let mut actions = row().gap(8.).items_center().flex_wrap();
    if firmware_installer::Package::hosted() {
        actions = actions.child(controls::outline(
            p,
            "firmware-hosted",
            "Use hosted firmware",
            !busy,
            State::hosted_update,
        ));
    }
    let mut card=col().gap(12.)
        .child(note("This updates the Neuron only. For a local build, choose a matching .bin linked at 0x2E000."))
        .child(chosen)
        .child(actions
            .child(controls::button(p,"firmware-choose","Choose local .bin",!busy,false).on_press(State::open_firmware))
            .child(controls::primary(p,"firmware-install","Install",s.can_flash(),State::ask_flash)));
    if matches!(s.flash, Flash::Idle | Flash::Confirm)
        && let Some(words) = instructions
    {
        card = card.child(note(&format!("Wait for the prompt. {words}")).key("flash-instructions"));
    }
    card = match &s.flash {
        Flash::Idle => card,
        Flash::Downloading => card.child(note("Downloading and verifying firmware…")),
        Flash::Confirm => card
            .child(note(
                "Keep the keyboard plugged in. Typing pauses during installation.",
            ))
            .child(
                row()
                    .gap(8.0)
                    .child(controls::primary(
                        p,
                        "firmware-confirm",
                        "Install now",
                        true,
                        State::start_flash,
                    ))
                    .child(controls::outline(
                        p,
                        "firmware-cancel",
                        "Cancel",
                        true,
                        State::cancel_flash,
                    )),
            ),
        Flash::Key => card.child(
            text(format!("{} You have 30 seconds.", instructions.unwrap_or("Confirm on the keyboard.")))
                .key("flash-key")
                .font(theme::BIG)
                .color(p.text)
                .wrap()
                .w_full(),
        ),
        Flash::Entering => card.child(note("Waiting for the loader to appear.")),
        Flash::Port {..} => {
            let card = card.child(note(
                "The keyboard is in its loader. Choose its serial port to continue.",
            ));
            #[cfg(target_arch = "wasm32")]
            let card = card.child(controls::primary(
                p,
                "flash-port",
                "Choose loader port",
                true,
                State::choose_loader_port,
            ));
            card
        }
        Flash::Running {
            stage: now,
            done,
            total,
        } => card
            .child(
                text(format!("{}: {done} of {total} bytes", stage(*now)))
                    .key("flash-stage")
                    .font(theme::STRONG)
                    .color(p.text),
            )
            .child(bar(p, *done, *total)),
        Flash::Restarting => card.child(note(
            "Installed and started. Waiting for the keyboard to come back; connect it from the Keyboard Manager if it does not.",
        )),
        Flash::Done => card.child(
            text("Firmware updated.")
                .key("flash-done")
                .font(theme::STRONG)
                .color(p.good),
        ),
        Flash::Failed(why) => card.child(surface::alert(p, "Update failed", why).key("flash-failed")),
    };
    card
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
        FirmwareStatus::Unknown(version) => (format!("Hosted version {version}"), p.soft),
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
    let running = match s.ready() {
        Some(kb) => col()
            .gap(6.0)
            .child(
                text(format!("Version {}", kb.device.version))
                    .key("firmware-version")
                    .font(theme::BIG)
                    .color(p.text),
            )
            .children(status(p, &kb.firmware_status))
            .child(surface::note(
                p,
                format!(
                    "{} {} on the {} controller, protocol {}.",
                    kb.device.vendor, kb.device.model, kb.device.board, kb.device.protocol
                ),
            )),
        None => surface::note(p, "Connect a keyboard to see its firmware."),
    };
    super::scrolling(
        p,
        "page-body",
        col()
            .gap(16.0)
            .max_w(760.0)
            .child(surface::card(p, "Running firmware", running))
            .child(surface::card(p, "Update", update(s, p))),
    )
}

mod install;
pub use install::first_install;
