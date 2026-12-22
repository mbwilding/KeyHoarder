use super::{bar, stage};
use crate::app::{Flash, Page, State, install::Stage as Install};
use crate::ui::components::{controls, surface};
use crate::ui::theme::{self, Palette};
use firmware_installer::{Driver, Target, targets};
use rune::{El, col, row, text};

pub fn first_install(s: &State, p: &Palette) -> El {
    let cancel = matches!(s.install.stage, Install::Loader(_) | Install::Reconnect(_));
    let heading = row()
        .items_center()
        .gap(12.)
        .child(crate::ui::components::nav::logo(p, 36.))
        .child(
            text("Install firmware")
                .font(theme::BIG)
                .color(p.text)
                .grow(1.)
                .shrink()
                .wrap(),
        )
        .child(controls::outline(
            p,
            "stock-back",
            if cancel { "Cancel and clear" } else { "Back" },
            !s.flash.busy(),
            |s| {
                if s.install.target.is_some() {
                    s.cancel_install();
                } else {
                    s.go(Page::Devices);
                }
            },
        ));
    let mut content = col()
        .w_full()
        .max_w(760.)
        .self_center()
        .gap(16.)
        .py(12.)
        .child(heading);
    if let Some(target) = s.install.target {
        let body = match target.profile.driver {
            Driver::FocusN2 => focus(s, p, target),
            _ => dfu(s, p, target),
        };
        content = content.child(surface::card(p, target.keyboard.name, body));
    } else {
        content = content.child(surface::note(
            p,
            "Choose your keyboard and hardware revision. Keep a backup and another input device handy. These installers are experimental.",
        ));
        for target in targets() {
            let use_case = match target.profile.driver {
                Driver::FocusN2 => "From stock only.",
                Driver::Stm32Dfu => "Install or update KeyHoarder.",
            };
            let label = format!("{} {use_case}", target.profile.description);
            let body = row()
                .items_center()
                .gap(12.)
                .flex_wrap()
                .child(surface::note(p, label).grow(1.).shrink().min_w(150.))
                .child(controls::outline(
                    p,
                    format!("stock-{}", target.firmware.artifact),
                    "Select",
                    true,
                    move |s| s.install.target = Some(target),
                ));
            content = content.child(surface::card(p, target.keyboard.name, body));
        }
    }
    super::super::body(p, content)
}

fn focus(s: &State, p: &Palette, target: Target) -> El {
    use firmware_installer::dygma::{Step, web};
    let note = |value: &str| surface::note(p, value);
    let alert = |value: &str| {
        text(value.to_owned())
            .font(theme::STRONG)
            .color(p.bad)
            .wrap()
            .w_full()
    };
    let title = |value: &str| {
        text(value.to_owned())
            .font(theme::HEADING)
            .color(p.text)
            .wrap()
            .w_full()
    };
    let action = |label| controls::primary(p, "stock-action", label, true, State::install_stock);
    let panel = col().w_full().gap(12.);
    if !web::supported() || !crate::device::web::supported() {
        return panel.child(note(
            "Use a desktop browser with Web Serial and WebHID over HTTPS or localhost.",
        ));
    }
    match &s.install.stage {
        Install::Start | Install::Stopped(_) | Install::Ready(_) => {
            let mut panel = panel
                .child(note(
                    "This wired build replaces both scanners and the Wireless Neuron. Wireless \
                operation and charging are unverified.",
                ))
                .child(note(
                    "Connect one keyboard by USB. Cable both halves and switch both batteries \
                off. Export a fresh JSON backup in Bazecor, then close it.",
                ))
                .child(alert(
                    "Installation can erase settings. Keep the original backup and leave USB \
                power connected. An interrupted write may need physical recovery.",
                ));
            if let Install::Stopped(why) = &s.install.stage {
                panel = panel.child(alert(why)).child(note(
                    "No firmware was written. If typing has paused, reconnect before trying again.",
                ));
            }
            let ready = matches!(s.install.stage, Install::Ready(_));
            if ready {
                panel = panel
                    .child(title("Backup ready"))
                    .child(note(
                        "We’ll compare the backup with the keyboard, keep the converted settings \
                in this tab, then restore, save and verify them automatically. Keep this \
                tab open.",
                    ))
                    .child(note(
                        "Pairings, desktop names, layer fade and unsupported timing options won’t \
                transfer. Wait for the key prompt.",
                    ));
            }
            let mut actions = row().gap(8.).flex_wrap().child(
                controls::button(
                    p,
                    "stock-backup",
                    if ready {
                        "Change backup"
                    } else {
                        "Choose Bazecor backup"
                    },
                    true,
                    !ready,
                )
                .on_press(State::pick_bazecor),
            );
            if ready {
                actions = actions.child(action("Select keyboard and install"));
            }
            panel.child(actions)
        }
        Install::Progress(step) => match step {
            Step::Checking => panel
                .child(title("Choose the stock keyboard serial port"))
                .child(note(
                    "Checking the Focus commands, backup and both halves. Leave the keys released.",
                )),
            Step::Key => panel
                .child(title(target.keyboard.flash_instructions))
                .child(note(
                    "You have 30 seconds. Keep both halves connected until the Neuron restarts.",
                )),
            Step::CheckingHalves => panel.child(title("Checking both scanners")),
            Step::Writing(side, done, total) => panel
                .child(title(&format!("Writing the {side} half")))
                .child(bar(p, *done, *total))
                .child(note(&format!("{done} of {total} blocks"))),
            Step::Restart => panel.child(title("Waiting for the Neuron loader")),
        },
        Install::Loader(error) => {
            let mut panel = panel.child(title("Both scanners verified")).child(note(
                "Choose the N2 loader port for the same Neuron. Keep only that keyboard \
                connected.",
            ));
            if let Some(why) = error {
                panel = panel.child(alert(why));
            }
            panel.child(row().child(action("Choose N2 loader")))
        }
        Install::Programming => match s.flash {
            Flash::Running {
                stage: current,
                done,
                total,
            } => panel
                .child(title(stage(current)))
                .child(bar(p, done, total)),
            _ => panel.child(title("Choose the Neuron loader port")),
        },
        Install::Recovery(why) => panel.child(alert(why)).child(note(
            "Keep your backup. Use the Neuron recovery button and desktop Bazecor to \
                return to stock. A damaged half may need separate recovery.",
        )),
        Install::Reconnecting => panel.child(title("Waiting for the keyboard to reconnect…")),
        Install::Restoring => panel
            .child(title("Restoring and verifying your settings…"))
            .child(note("Keep the keyboard connected.")),
        Install::Reconnect(error) => {
            let mut panel = panel
                .child(title("Reconnect to restore your settings"))
                .child(note(
                    "Choose the same keyboard to restore, save and verify the converted \
                settings. Cancelling clears the temporary copy in this tab.",
                ));
            if let Some(why) = error {
                panel = panel.child(alert(why));
            }
            panel.child(row().child(action("Connect and restore")))
        }
        _ => panel,
    }
}

fn dfu(s: &State, p: &Palette, target: Target) -> El {
    use firmware_installer::dfu::{Step, web};
    let note = |value: &str| surface::note(p, value);
    let action = |label| {
        row().child(controls::primary(
            p,
            "dfu-action",
            label,
            true,
            State::install_stock,
        ))
    };
    let panel = col().w_full().gap(12.);
    if !web::supported() {
        return panel.child(note(
            "Use a desktop browser with WebUSB over HTTPS or localhost.",
        ));
    }
    match &s.install.stage {
        Install::Start | Install::Stopped(_) => {
            let mut panel = panel
                .child(note(
                    "Install KeyHoarder or update an existing installation. Updates preserve the settings pages. If you use Oryx, save your layout separately. The backup excludes external EEPROM.",
                ))
                .child(note(
                    "Close other flashing tools and connect only this keyboard.",
                ))
                .child(
                    text(target.keyboard.flash_instructions)
                        .font(theme::STRONG)
                        .color(p.text)
                        .wrap(),
                );
            if let Install::Stopped(why) = &s.install.stage {
                panel = panel.child(
                    text(why.clone())
                        .font(theme::STRONG)
                        .color(p.bad)
                        .wrap()
                        .w_full(),
                );
            }
            panel.child(action("Connect and read flash"))
        }
        Install::Dfu(step, done, total) => {
            let label = match step {
                Step::Backup => "Reading internal flash",
                Step::Compare => "Checking against the backup",
                Step::Erase => "Erasing application pages",
                Step::Write => "Writing firmware",
                Step::Verify => "Checking every byte",
                Step::Restart => "Restarting the keyboard",
            };
            panel.child(note(label)).child(bar(p, *done, *total))
        }
        Install::Download(data) => panel
            .child(note(if data.is_update() {
                "KeyHoarder detected. The update leaves the settings pages untouched."
            } else {
                "Stock firmware detected. KeyHoarder will start with its own layout."
            }))
            .child(note(&format!(
                "Read {} KiB of internal flash. Download the original firmware for \
                recovery before continuing.",
                data.bytes().len() / 1024
            )))
            .child(
                row().child(
                    controls::button(p, "dfu-download", "Download backup", true, true)
                        .on_press(State::download_dfu),
                ),
            ),
        Install::Confirm(data) => panel
            .child(note(
                "Check that the backup downloaded. This will replace the keyboard \
                firmware. Keep USB power connected until verification finishes.",
            ))
            .child(action(if data.is_update() {
                "Update KeyHoarder"
            } else {
                "Install KeyHoarder"
            })),
        Install::Recovery(why) => panel.child(note(why)).child(note(
            "Keep your backup. If the keyboard does not restart, return to DFU mode \
                and use ZSA’s recovery tool.",
        )),
        Install::Done => panel
            .child(note(
                "Firmware verified. After the keyboard restarts, connect it in Keyboard \
                Manager to check your layout.",
            ))
            .child(controls::outline(
                p,
                "dfu-done",
                "Keyboard Manager",
                true,
                |s| s.go(crate::app::Page::Devices),
            )),
        _ => panel,
    }
}
