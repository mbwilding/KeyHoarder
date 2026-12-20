//! Firmware Update: what is running and how to update it.

use crate::app::State;
use crate::ui::components::surface;
use crate::ui::theme::{self, Palette};
use crate::ui::{header, pages::body};
use rune::{El, col, el, text};

const STEPS: [&str; 4] = [
    "Back up the settings first: cargo flash-neuron --backup <file>",
    "Enter the loader with the top left key: cargo flash-neuron --enter-bootloader persistence",
    "Install the reviewed image with the guarded upgrade described in docs/neuron-flash.md",
    "Restore and save the settings, then check them here",
];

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
    let mut steps = col().gap(8.0);
    for (i, step) in STEPS.iter().enumerate() {
        steps = steps.child(
            text(format!("{}. {step}", i + 1))
                .font(theme::BODY)
                .color(p.soft)
                .wrap()
                .w_full(),
        );
    }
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
                .child(surface::card(
                    p,
                    "Updating",
                    col()
                        .gap(12.0)
                        .child(surface::note(
                            p,
                            "Flashing from the Configurator is not available yet. Until it is, update from the command line. Nothing on this page changes the keyboard.",
                        ))
                        .child(steps),
                )),
        ))
}
