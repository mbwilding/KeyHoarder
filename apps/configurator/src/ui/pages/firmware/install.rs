use super::{bar, stage};
use crate::app::{Flash, Page, State, install::Stage as Install};
use crate::ui::components::{controls, keyboard, surface};
use crate::ui::theme::{self, Palette};
use firmware_installer::{Driver, Target, dfu, dygma, targets};
use rune::{El, col, el, row, text};

pub fn first_install(s: &State, p: &Palette) -> El {
    let cancel = matches!(
        s.install.stage,
        Install::Loader(_)
            | Install::Reconnect(_)
            | Install::Fetching { resume: true }
            | Install::Unavailable { resume: true, .. }
    );
    let narrow = crate::ui::narrow();
    let heading = row()
        .items_center()
        .gap(12.)
        .child(crate::ui::components::nav::logo(
            p,
            if narrow { 28. } else { 36. },
        ))
        .child(
            text("Install firmware")
                .font(if narrow { theme::TITLE } else { theme::BIG })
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
        .max_w(720.)
        .self_center()
        .gap(16.)
        .py(12.)
        .child(heading);
    if let Some(target) = s.install.target {
        let body = match &s.install.stage {
            Install::Fetching { .. } => surface::note(p, "Downloading and verifying firmware…"),
            Install::Unavailable { resume, why } => {
                let resume = *resume;
                panel()
                    .child(surface::alert(p, "Firmware unavailable", why))
                    .child(row().child(controls::primary(
                        p,
                        "firmware-retry",
                        "Retry download",
                        true,
                        move |s| s.select_install(target, resume),
                    )))
            }
            _ if target.profile.driver == Driver::FocusN2 => focus(s, p, target),
            _ => stm32(s, p, target),
        };
        let card = col()
            .gap(20.)
            .w_full()
            .child(
                row()
                    .items_center()
                    .gap(14.)
                    .child(keyboard::thumbnail(p, target.keyboard, [90., 44.], None))
                    .child(
                        text(target.keyboard.name)
                            .font(theme::TITLE)
                            .color(p.text)
                            .shrink()
                            .wrap(),
                    ),
            )
            .child(steps(p, target.profile.driver, &s.install.stage))
            .child(body);
        content = content.child(surface::card(p, "", card));
    } else {
        content = content.child(surface::note(
            p,
            "Experimental. Connect one keyboard and close other flashing tools.",
        ));
        for target in targets() {
            content = content.child(surface::keyboard_entry(
                p,
                &format!("stock-{}", target.firmware.artifact),
                Some(target.keyboard),
                target.keyboard.name,
                target.profile.description,
                "Select",
                move |s| s.select_install(target, false),
            ));
        }
    }
    super::super::body(p, content)
}

fn steps(p: &Palette, driver: Driver, current: &Install) -> El {
    let labels: &[&str] = match driver {
        Driver::FocusN2 => &["Backup", "Halves", "Neuron", "Restore"],
        Driver::Stm32Dfu => &["Connect", "Backup", "Install"],
    };
    let active = match current {
        Install::Progress(
            dygma::Step::Key | dygma::Step::Writing(..) | dygma::Step::CheckingHalves,
        )
        | Install::Download(..) => 1,
        Install::Progress(dygma::Step::Restart)
        | Install::Loader(_)
        | Install::Programming
        | Install::Confirm(_)
        | Install::Fetching { resume: true }
        | Install::Unavailable { resume: true, .. } => 2,
        Install::Reconnect(_) | Install::Reconnecting | Install::Restoring | Install::Done => 3,
        Install::Dfu(step, ..) if *step != dfu::Step::Backup => 2,
        Install::Recovery(_) => return el().h(1.).w_full().fill(p.line),
        _ => 0,
    };
    let mut strip = row().w_full().gap(8.);
    for (i, label) in labels.iter().enumerate() {
        let (ink, line) = match i.cmp(&active) {
            std::cmp::Ordering::Less => (p.good, p.good),
            std::cmp::Ordering::Equal => (p.accent_soft, p.accent),
            std::cmp::Ordering::Greater => (p.muted, p.line),
        };
        strip = strip.child(
            col()
                .w(0.)
                .grow(1.)
                .gap(7.)
                .child(text(*label).font(theme::SMALL).color(ink))
                .child(el().w_full().h(3.).radius(1.5).fill(line)),
        );
    }
    strip
}

fn panel() -> El {
    col().w_full().gap(14.)
}

fn title(p: &Palette, label: &str) -> El {
    text(label)
        .font(theme::HEADING)
        .color(p.text)
        .wrap()
        .w_full()
}

fn caution(p: &Palette, message: &str) -> El {
    row()
        .w_full()
        .gap(9.)
        .padding(12.)
        .radius(theme::RADIUS)
        .fill(p.card.mix(p.warn, 0.04))
        .child(
            el().size(18., 18.).shape(
                rune::Shape::new()
                    .stroke_svg(
                        "M12 3 2 21h20zM12 10v4M12 17v0.5",
                        2.,
                        rune::LineCap::Round,
                        p.warn,
                    )
                    .view_box(24., 24.),
            ),
        )
        .child(
            text(message)
                .font(theme::BODY)
                .color(p.text)
                .grow(1.)
                .shrink()
                .wrap(),
        )
}

fn action(p: &Palette, label: &str) -> El {
    controls::primary(p, "install-action", label, true, State::install_stock)
}

fn progress(p: &Palette, label: &str, done: usize, total: usize) -> El {
    let mut head = row()
        .items_center()
        .gap(8.)
        .child(title(p, label).grow(1.).shrink());
    if let Some(percent) = (done * 100).checked_div(total) {
        head = head.child(
            text(format!("{percent}%"))
                .font(theme::STRONG)
                .color(p.accent_soft),
        );
    }
    panel()
        .child(head)
        .child(bar(p, done, total))
        .child(surface::note(p, "Keep USB connected."))
}

fn focus(s: &State, p: &Palette, target: Target) -> El {
    use dygma::Step;
    if !dygma::web::supported() || !crate::device::web::supported() {
        return surface::alert(
            p,
            "Browser unsupported",
            "Use desktop Chrome or Edge with Web Serial and WebHID.",
        );
    }
    let pick = |label, primary| {
        controls::button(p, "stock-backup", label, true, primary).on_press(State::pick_bazecor)
    };
    let mut content = panel();
    match &s.install.stage {
        Install::Start | Install::Stopped(_) => {
            if let Install::Stopped(why) = &s.install.stage {
                content = content.child(surface::alert(p, "Backup unavailable", why));
            } else {
                content = content
                    .child(title(p, "Cable both halves and switch both batteries off."))
                    .child(surface::note(p, "Export a JSON backup in Bazecor, then close it."));
            }
            content.child(row().child(pick("Choose Bazecor backup", true)))
        }
        Install::Ready(_, Some(why)) => content
            .child(surface::alert(p, "Nothing was written", why))
            .child(row().gap(10.).flex_wrap()
                .child(action(p, "Retry installation"))
                .child(pick("Change backup", false))),
        Install::Ready(_, None) => content
            .child(title(p, "Backup loaded"))
            .child(surface::note(p, "We’ll check your backup, install wired firmware on both halves and the Neuron, then restore supported settings."))
            .child(caution(p, "Settings may be erased. Keep your backup and stay connected with this tab open."))
            .child(row().gap(10.).flex_wrap()
                .child(action(p, "Start installation"))
                .child(pick("Change backup", false))),
        Install::Progress(step) => match step {
            Step::Checking => content.child(title(p, "Select the stock keyboard port"))
                .child(surface::note(p, "Keep keys released while we check your backup.")),
            Step::Key => content.child(title(p, target.keyboard.flash_instructions))
                .child(caution(p, "Confirm within 30 seconds. Installation can erase settings. Keep USB connected.")),
            Step::CheckingHalves => title(p, "Checking both scanners…"),
            Step::Writing(side, done, total) => progress(p, &format!("Writing the {side} half"), *done, *total),
            Step::Restart => title(p, "Waiting for the Neuron loader…"),
        },
        Install::Loader(error) => {
            content = if let Some(why) = error {
                content.child(surface::alert(p, "Loader connection failed", why))
            } else {
                content.child(title(p, "Both halves verified"))
            };
            content.child(surface::note(p, "Select the N2 loader for the same Neuron."))
                .child(row().child(action(p, "Choose N2 loader")))
        }
        Install::Programming => match s.flash {
            Flash::Running {stage: current, done, total} => progress(p, stage(current), done, total),
            _ => title(p, "Choose the Neuron loader port"),
        },
        Install::Recovery(why) => content
            .child(surface::alert(p, "Check the keyboard before continuing", why))
            .child(surface::note(p, "Keep your backup. Use the Neuron recovery button and desktop Bazecor to return to stock. A damaged half may need separate recovery.")),
        Install::Reconnecting => title(p, "Waiting for the keyboard to reconnect…"),
        Install::Restoring => title(p, "Restoring and verifying settings…"),
        Install::Reconnect(error) => {
            if let Some(why) = error {
                content = content.child(surface::alert(p, "Restore incomplete", why));
            }
            content.child(title(p, "Select the same keyboard to restore settings."))
                .child(surface::note(p, "Cancelling clears the temporary copy in this tab."))
                .child(row().child(action(p, "Connect and restore")))
        }
        _ => content,
    }
}

fn stm32(s: &State, p: &Palette, target: Target) -> El {
    use dfu::Step;
    if !dfu::web::supported() {
        return surface::alert(
            p,
            "Browser unsupported",
            "Use desktop Chrome or Edge with WebUSB.",
        );
    }
    let mut content = panel();
    match &s.install.stage {
        Install::Start | Install::Stopped(_) => {
            if let Install::Stopped(why) = &s.install.stage {
                return content.child(surface::alert(p, "Could not read the keyboard", why))
                    .child(row().child(action(p, "Retry connection")));
            }
            content.child(title(p, target.keyboard.flash_instructions))
                .child(surface::note(p, "Save your Oryx layout separately. The backup excludes external EEPROM."))
                .child(row().child(action(p, "Connect and read flash")))
        }
        Install::Dfu(step, done, total) => {
            let label = match step {
                Step::Backup => "Reading internal flash",
                Step::Compare => "Checking the backup",
                Step::Erase => "Erasing application pages",
                Step::Write => "Writing firmware",
                Step::Verify => "Verifying firmware",
                Step::Restart => "Restarting the keyboard",
            };
            progress(p, label, *done, *total)
        }
        Install::Download(data, error) => {
            if let Some(why) = error {
                content = content.child(surface::alert(p, "Backup download failed", why));
            }
            content.child(title(p, if data.is_update() { "KeyHoarder detected" } else { "Stock firmware detected" }))
                .child(surface::note(p, format!("Save a {} KiB recovery copy before continuing.", data.bytes().len() / 1024)))
                .child(row().child(controls::button(p, "dfu-download", "Download backup", true, true)
                        .on_press(State::download_dfu)))
        }
        Install::Confirm(data) => content
            .child(title(p, if data.is_update() { "Your settings will be preserved." } else { "KeyHoarder will start with its default layout." }))
            .child(caution(p, "Check that your backup downloaded. Keep USB connected while firmware is replaced."))
            .child(row().child(action(p, if data.is_update() { "Update KeyHoarder" } else { "Install KeyHoarder" }))),
        Install::Recovery(why) => content
            .child(surface::alert(p, "Installation stopped", why))
            .child(surface::note(p, "Keep your backup. If the keyboard won’t restart, enter bootloader mode and flash your layout in Oryx.")),
        Install::Done => content.child(title(p, "Firmware verified"))
            .child(surface::note(p, "Reconnect in Keyboard Manager to check your layout."))
            .child(row().child(controls::outline(p, "dfu-done", "Keyboard Manager", true,
                |s| s.go(Page::Devices)))),
        _ => content,
    }
}
