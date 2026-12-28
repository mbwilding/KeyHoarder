//! Firmware Update: what is running, and installing an image through the loader.

use crate::app::{FirmwareStatus, Flash, Keyboard, State, flash::HalvesStatus};
use crate::ui::components::{controls, surface};
use crate::ui::theme::{self, Palette};
use config_protocol::{Link, Side};
use dygma_neuron_loader::Stage;
use firmware_installer::dygma::halves;
use rune::{El, col, row, text};

const LATEST: &str = "Get latest firmware";
const FILE: &str = "Choose a file";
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
        Step::Current => return (format!("Skipped the {name} half · already matched"), 1, 1),
        Step::Updated => ("Updated", 1, 1),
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

fn wired_guide(p: &Palette) -> El {
    text("Wired installation and recovery guide")
        .key("wired-guide")
        .font(theme::STRONG)
        .color(p.accent_soft)
        .wrap()
        .focusable(true)
        .href("https://github.com/mbwilding/KeyHoarder/blob/main/docs/devices/dygma/defy.md#wired-neuron-installation-and-updates")
}

fn risk_notice(s: &State, p: &Palette) -> El {
    let mut notice = col()
        .key("firmware-risk")
        .w_full()
        .gap(7.)
        .padding(14.)
        .radius(theme::CARD_RADIUS)
        .fill(p.card.mix(p.warn, 0.06))
        .border(1., p.card.mix(p.warn, 0.45));
    if s.experimental_firmware() {
        notice = notice.child(
            text("Experimental firmware. Installation and recovery have not been tested on this hardware.")
                .font(theme::STRONG).color(p.warn).wrap().w_full(),
        );
    }
    notice = notice
        .child(text("Flashing can erase settings or permanently damage your keyboard. The manufacturer’s warranty may not cover damage caused by custom firmware. Check your model and back up your layout.")
            .font(theme::BODY).color(p.text).wrap().w_full())
        .child(text("Read the disclaimer").key("firmware-disclaimer")
            .font(theme::STRONG).color(if p.dark {p.accent_soft} else {p.accent})
            .focusable(true).hover_brightness(1.15).self_start()
            .href("https://github.com/mbwilding/KeyHoarder/blob/main/DISCLAIMER.md"));
    if s.needs_acknowledgement() {
        let label = "I accept the risks of flashing firmware";
        notice.child(
            controls::check_with(
                p,
                "accept-firmware-risk",
                label,
                text(label)
                    .font(theme::STRONG)
                    .color(p.text)
                    .wrap()
                    .grow(1.)
                    .shrink(),
                s.install.risk_accepted,
                !s.flash.busy(),
                |s| s.install.risk_accepted = !s.install.risk_accepted,
            )
            .role("checkbox")
            .w_full(),
        )
    } else {
        notice.child(
            text("By continuing, you accept these risks.")
                .font(theme::STRONG)
                .color(p.text)
                .wrap()
                .w_full(),
        )
    }
}

fn update(s: &State, p: &Palette) -> El {
    let note = |words: &str| surface::note(p, words.to_owned());
    if s.ready().and_then(|kb| kb.layout).is_some_and(|board| {
        board.firmware.iter().any(|f| {
            f.first_install
                .is_some_and(|i| i.driver == firmware_installer::Driver::FocusUf2)
        })
    }) {
        return col().gap(10.)
            .child(controls::experimental(p))
            .child(risk_notice(s, p))
            .children(s.risk_cleared().then(|| note("Update the Wired Neuron by copying its UF2 to RPI-RP2. Updating the halves requires the stock Neuron firmware. Back up your layout first.").key("flash-instructions")))
            .child(wired_guide(p));
    }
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
                .child(note(words).key("flash-instructions"))
                .child(risk_notice(s, p)),
        };
    }
    let mut card = col().gap(12.);
    let clean = !s.saving && !s.discarding && s.ready().is_some_and(|kb| !kb.dirty);
    match &s.flash {
        Flash::Done => card
            .child(
                text(s.flash_summary())
                    .key("flash-done")
                    .wrap()
                    .w_full()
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
            let kb = s.ready().unwrap();
            let halves = kb.halves_status();
            let skip_halves = matches!(halves, Some(HalvesStatus::Current | HalvesStatus::Newer));
            let instruction = match kb.firmware_status {
                FirmwareStatus::Current if !skip_halves => {
                    if online {
                        let label = if halves == Some(HalvesStatus::Older) {
                            "Update halves"
                        } else {
                            "Check and update halves"
                        };
                        actions = actions.child(controls::primary(
                            p,
                            "firmware-halves",
                            label,
                            true,
                            State::hosted_halves,
                        ));
                    }
                    "Connect both halves by cable. The installer skips the Neuron and any half that already matches."
                }
                FirmwareStatus::Update(_) => {
                    if online {
                        actions = actions.child(controls::primary(
                            p,
                            "firmware-hosted",
                            if skip_halves { "Update Neuron" } else { LATEST },
                            true,
                            State::hosted_update,
                        ));
                    }
                    if skip_halves {
                        "Only the Neuron needs an update. Your saved layout stays on the keyboard."
                    } else {
                        "Update the Neuron first. After it restarts, the installer verifies its version before offering to check the halves."
                    }
                }
                FirmwareStatus::Checking => {
                    "Wait for the Neuron version check before updating the halves."
                }
                _ => {
                    if online && !s.simulated() && kb.firmware_status != FirmwareStatus::Failed {
                        actions = actions.child(controls::outline(
                            p,
                            "firmware-refresh",
                            "Check again",
                            true,
                            State::check_firmware,
                        ));
                    }
                    if kb.firmware_status == FirmwareStatus::Current {
                        "No automatic update available. Choose a file to install a specific version."
                    } else {
                        "The Neuron version must match this release before you can update the halves."
                    }
                }
            };
            card.child(note(instruction))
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
        Flash::CheckingNeuron => card.child(note("Verifying the connected Neuron…")),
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
            card = card.child(note(if !clean {
                "Save or discard your changes before updating."
            } else if let Some(reason) = s.flash_blocker() {
                reason
            } else if s.updating_halves() {
                "Keep both halves cabled. Typing will pause. The installer skips matching halves and replaces any other firmware, including custom builds."
            } else if s.next_halves.is_some() {
                "Keep USB connected. After the Neuron restarts, you’ll confirm the check for both halves separately."
            } else {
                "Keep your keyboard connected. Typing will pause while the Neuron updates."
            }));
            if let Some(words) = instructions
                && s.flash_blocker().is_none()
            {
                card = card.child(
                    note(&format!("Wait for the prompt. {words}")).key("flash-instructions"),
                );
            }
            card.child(risk_notice(s, p)).child(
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

fn missing_version(side: Option<&Side>) -> &'static str {
    match side.and_then(Side::link) {
        Some(Link::Radio) => "Unavailable over RF",
        Some(Link::Bluetooth) => "Unavailable over Bluetooth",
        Some(Link::Cable) => "Version not reported",
        None if side.is_some_and(|s| !s.connected) => "Disconnected",
        None => "Unavailable",
    }
}

fn scanners(kb: &Keyboard, p: &Palette) -> Option<El> {
    let versions = kb.scanner_versions();
    if kb.scanner_release.is_none() && versions == [None, None] {
        return None;
    }
    let [left, right] = [0, 1].map(|i| match &versions[i] {
        Some(version) => version.to_string(),
        None => missing_version(kb.sides.as_ref().map(|sides| &sides[i])).to_owned(),
    });
    let mut body = col().gap(6.).child(
        text(format!("Left · {left}\nRight · {right}"))
            .key("scanner-versions")
            .font(theme::STRONG)
            .color(p.text)
            .wrap()
            .w_full(),
    );
    let Some(release) = kb.scanner_release.as_ref() else {
        return Some(surface::card(p, "Keyboard halves", body));
    };
    let state = kb.halves_status()?;
    let (message, ink) = match state {
        HalvesStatus::Older => {
            let label = match versions.each_ref().map(|v| {
                v.as_ref()
                    .is_some_and(|v| v.cmp_precedence(release).is_eq())
            }) {
                [true, false] => "Right half update available",
                [false, true] => "Left half update available",
                _ => "Update available",
            };
            (format!("{label} · {release}"), p.accent_soft)
        }
        HalvesStatus::Current => ("Both halves up to date".into(), p.good),
        HalvesStatus::Newer => (
            format!("A half is newer than {release}. Both halves will be skipped."),
            p.soft,
        ),
        HalvesStatus::Unknown => (format!("Latest version · {release}"), p.soft),
    };
    body = body.child(
        text(message)
            .key("scanner-status")
            .font(theme::STRONG)
            .color(ink)
            .wrap()
            .w_full(),
    );
    if state == HalvesStatus::Unknown {
        let cabled = kb
            .sides
            .is_some_and(|sides| sides.iter().all(|side| side.link() == Some(Link::Cable)));
        let hint = if cabled {
            "Older firmware may not report a version. The installer can check both halves."
        } else {
            "Connect both halves to the Neuron by cable to read their versions."
        };
        body = body.child(surface::note(p, hint));
    }
    Some(surface::card(p, "Keyboard halves", body))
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
            .children(s.ready().and_then(|kb| scanners(kb, p)))
            .child(surface::card(p, "Update", update(s, p))),
    )
}

mod install;
pub use install::first_install;

#[test]
fn missing_versions_explain_the_half_connection() {
    let mut side = Side {
        connected: true,
        ..Side::default()
    };
    for (device, expected) in [
        (3, "Unavailable over RF"),
        (10, "Unavailable over Bluetooth"),
        (1, "Version not reported"),
    ] {
        side.device = device;
        assert_eq!(missing_version(Some(&side)), expected);
    }
    side.connected = false;
    assert_eq!(missing_version(Some(&side)), "Disconnected");
    assert_eq!(missing_version(None), "Unavailable");
}
