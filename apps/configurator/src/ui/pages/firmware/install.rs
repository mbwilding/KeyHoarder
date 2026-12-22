use super::{bar, stage};
use crate::app::{Flash, Page, State, install::Stage as Install};
use crate::ui::components::{controls, keyboard, surface};
use crate::ui::theme::{self, Palette};
use firmware_installer::{Driver, Package, Target, dfu, dygma, targets};
use rune::{El, col, el, row, text};

pub fn first_install(s: &State, p: &Palette) -> El {
    let cancel =
        s.install.resume || matches!(s.install.stage, Install::Loader(_) | Install::Reconnect(_));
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
            Install::Fetching => surface::note(p, "Loading and verifying firmware…"),
            Install::Source(error) => source(s, p, target, error.as_deref()),
            _ if target.profile.driver == Driver::FocusN2 => focus(s, p, target),
            _ => stm32(s, p, target),
        };
        let mut card = col().gap(20.).w_full().child(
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
        );
        if !matches!(s.install.stage, Install::Source(_) | Install::Fetching) {
            if let Some(source) = &s.install.source {
                card = card.child(surface::note(p, source));
            }
            card = card.child(steps(p, target.profile.driver, &s.install.stage));
        }
        content = content.child(surface::card(p, "", card.child(body)));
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

fn source(s: &State, p: &Palette, target: Target, error: Option<&str>) -> El {
    let mut content = panel();
    if let Some(why) = error {
        content = content.child(surface::alert(p, "Firmware unavailable", why));
    }
    if s.resuming_hosted() {
        return content.child(row().child(controls::primary(
            p,
            "retry-hosted",
            "Retry download",
            true,
            State::download_package,
        )));
    }
    let scanner = s.picking_scanner();
    let paired = target.profile.scanner_artifact.is_some();
    let mut actions = row().gap(10.).flex_wrap();
    let hosted = Package::hosted() && !scanner && !s.install.resume;
    if hosted {
        actions = actions.child(controls::primary(
            p,
            "hosted-firmware",
            "Use hosted firmware",
            true,
            State::download_package,
        ));
    }
    let label = if scanner {
        content = content.child(surface::note(
            p,
            s.install.source.clone().unwrap_or_default(),
        ));
        "Choose keyscanner .bin"
    } else if paired {
        "Choose Neuron .bin"
    } else {
        "Choose local .bin"
    };
    content = content.child(title(
        p,
        if scanner {
            "Choose the matching image for both halves."
        } else if s.install.resume {
            "Select the original Neuron and keyscanner files to resume."
        } else if paired {
            "From stock only. Use a matching Neuron and keyscanner pair."
        } else {
            "Install or update KeyHoarder."
        },
    ));
    actions = actions.child(
        controls::button(p, "local-firmware", label, true, !hosted).on_press(State::choose_part),
    );
    if scanner {
        let resume = s.install.resume;
        actions = actions.child(controls::outline(
            p,
            "reset-source",
            "Start over",
            true,
            move |s| s.select_install(target, resume),
        ));
    }
    content.child(actions)
}

fn steps(p: &Palette, driver: Driver, current: &Install) -> El {
    let labels: &[&str] = match driver {
        Driver::FocusN2 => &["Backup", "Halves", "Neuron", "Restore"],
        Driver::Stm32Dfu => &["Check", "Install", "Connect"],
    };
    let active = match current {
        Install::Progress(
            dygma::Step::Key | dygma::Step::Writing(..) | dygma::Step::CheckingHalves,
        )
        | Install::Confirm(_) => 1,
        Install::Dfu(step, ..) if *step != dfu::Step::Identify => 1,
        Install::Progress(dygma::Step::Restart)
        | Install::Loader(_)
        | Install::Programming
        | Install::Done(_) => 2,
        Install::Reconnect(_) | Install::Reconnecting | Install::Restoring => 3,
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
    #[cfg(not(any(target_arch = "wasm32", target_os = "linux")))]
    if !crate::device::supported() {
        return surface::alert(
            p,
            "HID restore unavailable",
            "Use the web installer for this keyboard on this platform.",
        );
    }
    #[cfg(target_arch = "wasm32")]
    if !dygma::web::supported() || !crate::device::web::supported() {
        return surface::alert(
            p,
            "Browser unsupported",
            "Use desktop Chrome or Edge with Web Serial and WebHID.",
        );
    }
    let web = cfg!(target_arch = "wasm32");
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
            .child(caution(p, "Settings may be erased. Keep your backup and stay connected until the restore finishes."))
            .child(row().gap(10.).flex_wrap()
                .child(action(p, "Start installation"))
                .child(pick("Change backup", false))),
        Install::Progress(step) => match step {
            Step::Checking => content.child(title(p, if web {"Select the stock keyboard port"} else {"Checking keyboard and backup…"}))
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
            content.child(surface::note(p, if web {"Select the N2 loader for the same Neuron."}else{"Keep only this Neuron connected."}))
                .child(row().child(action(p, if web {"Choose N2 loader"} else {"Install Neuron firmware"})))
        }
        Install::Programming => match s.flash {
            Flash::Running {stage: current, done, total} => progress(p, stage(current), done, total),
            _ => title(p, if web {"Choose the Neuron loader port"}else{"Checking the Neuron loader…"}),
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
            content.child(title(p, "Reconnect the same keyboard to restore settings."))
                .child(surface::note(p, "Cancelling clears the temporary backup."))
                .child(row().child(action(p, "Connect and restore")))
        }
        _ => content,
    }
}

fn stm32(s: &State, p: &Palette, target: Target) -> El {
    use dfu::Step;
    #[cfg(target_arch = "wasm32")]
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
                .child(surface::note(p, "Keep your Oryx layout if you plan to return to stock."))
                .child(row().child(action(p, "Check keyboard")))
        }
        Install::Dfu(step, done, total) => {
            let label = match step {
                Step::Identify => "Identifying the keyboard",
                Step::Compare => "Checking for changes",
                Step::Erase => "Erasing application pages",
                Step::Write => "Writing firmware",
                Step::Verify => "Verifying firmware",
                Step::Restart => "Restarting the keyboard",
            };
            progress(p, label, *done, *total)
        }
        Install::Confirm(data) => content
            .child(title(p, if data.is_update() { "Your settings will be preserved." } else { "KeyHoarder will start with its default layout." }))
            .child(caution(p, "Keep USB connected until the keyboard restarts."))
            .child(row().child(action(p, if data.is_update() { "Update KeyHoarder" } else { "Install KeyHoarder" }))),
        Install::Recovery(why) => content
            .child(surface::alert(p, "Installation stopped", why))
            .child(surface::note(p, "If the keyboard won’t restart, enter bootloader mode and flash your layout in Oryx.")),
        Install::Done(error) => {
            content = content.child(title(p, "Firmware verified"));
            if let Some(why) = error {
                content = content.child(surface::alert(p, "Keyboard not connected", why));
            }
            let hint = if cfg!(target_arch = "wasm32") {
                "Select the restarted keyboard in the browser to open your layout."
            } else if crate::device::supported() {
                "Connect the restarted keyboard to open your layout."
            } else {
                "Open keyhoarder.com in desktop Chrome or Edge to edit your layout."
            };
            let mut buttons = row().gap(10.).flex_wrap();
            if crate::device::supported() {
                buttons = buttons.child(controls::primary(
                    p, "dfu-connect", &format!("Connect {}", target.keyboard.name),
                    !s.flash.busy(), State::connect_installed,
                ));
            }
            content.child(surface::note(p, hint))
                .child(buttons.child(controls::outline(p, "dfu-done", "Keyboard Manager", !s.flash.busy(),
                |s| s.go(Page::Devices))))
        }
        _ => content,
    }
}
