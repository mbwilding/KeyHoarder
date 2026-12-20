//! Firmware Update: what is running, and installing an image through the loader.

use crate::app::{Flash, State};
use crate::ui::components::{controls, surface};
use crate::ui::theme::{self, Palette};
use crate::ui::{header, pages::body};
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
    let instructions = s
        .ready()
        .and_then(|kb| kb.layout)
        .map(|board| board.flash_instructions);
    if !s.supports_flash() && !s.flash.busy() {
        return match instructions {
            None => match &s.flash {
                Flash::Failed(why) => note(why).key("flash-failed"),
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
    let mut card = col()
        .gap(12.0)
        .child(note(
            "Choose a Defy wireless controller .bin linked at 0x2E000. Without key entry, the next update requires the internal button. Save your changes first.",
        ))
        .child(chosen)
        .child(
            row()
                .gap(8.0)
                .items_center()
                .child(
                    el().key("firmware-choose")
                        .role("button")
                        .label("Choose image")
                        .focusable(!busy)
                        .disabled(busy)
                        .px(16.0)
                        .py(8.0)
                        .radius(theme::RADIUS)
                        .border(1.0, p.faint)
                        .hover_fill(p.chip)
                        .on_press(State::open_firmware)
                        .child(text("Choose image").font(theme::STRONG).color(p.soft)),
                )
                .child(controls::primary(
                    p,
                    "firmware-install",
                    "Install",
                    s.can_flash(),
                    State::ask_flash,
                )),
        );
    if matches!(s.flash, Flash::Idle | Flash::Confirm)
        && let Some(words) = instructions
    {
        card = card.child(note(&format!("Wait for the prompt. {words}")).key("flash-instructions"));
    }
    card = match &s.flash {
        Flash::Idle => card,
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
        Flash::Port => {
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
        Flash::Failed(why) => card.child(
            text(why.clone())
                .key("flash-failed")
                .font(theme::STRONG)
                .color(p.bad)
                .wrap()
                .w_full(),
        ),
    };
    card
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
            .child(surface::note(
                p,
                format!(
                    "{} {} on the {} controller, protocol {}.",
                    kb.device.vendor, kb.device.model, kb.device.board, kb.device.protocol
                ),
            )),
        None => surface::note(p, "Connect a keyboard to see its firmware."),
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(header(s, p, el()))
        .child(body(
            p,
            col()
                .gap(16.0)
                .max_w(760.0)
                .child(surface::card(p, "Running firmware", running))
                .child(surface::card(p, "Update", update(s, p))),
        ))
}
