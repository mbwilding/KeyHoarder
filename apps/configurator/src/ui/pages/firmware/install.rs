use super::{bar, stage};
use crate::app::{Flash, Page, State, install::Stage as Install};
use crate::ui::components::{catalogue, controls, keyboard, surface};
use crate::ui::theme::{self, Palette};
use firmware_installer::{Driver, Package, Target, dfu, dygma};
use rune::{El, col, el, row, text};

pub fn first_install(s: &State, p: &Palette) -> El {
    let cancel =
        s.install.resume || matches!(s.install.stage, Install::Loader(_) | Install::Reconnect(_));
    let narrow = crate::ui::narrow();
    let heading = row()
        .items_center()
        .gap(12.)
        .children((!narrow || !cancel).then(|| {
            crate::ui::components::nav::logo(
                p,
                if narrow { 28. } else { 36. },
                !cancel && !s.flash.busy(),
            )
        }))
        .child(
            text("Install firmware")
                .font(if narrow { theme::HEADING } else { theme::BIG })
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
                } else if !catalogue::back(s) {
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
            _ if matches!(target.profile.driver, Driver::FocusN2 | Driver::FocusUf2) => {
                focus(s, p, target)
            }
            _ => stm32(s, p, target),
        };
        let mut card = col().gap(20.).w_full().child(
            row()
                .items_center()
                .gap(14.)
                .child(keyboard::thumbnail(p, target.keyboard, [90., 44.], None))
                .child(surface::model_title(
                    p,
                    target.keyboard.display_name,
                    target
                        .keyboard
                        .experimental
                        .then(|| controls::experimental(p).key("install-experimental")),
                )),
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
            "This installer is experimental. Connect one keyboard and close other keyboard apps.",
        ));
        content = catalogue::choices(s, p, content, catalogue::Mode::Install);
    }
    super::super::body(p, content)
}

fn source(s: &State, p: &Palette, target: Target, error: Option<&str>) -> El {
    let mut content = panel();
    if let Some(why) = error {
        content = content.child(surface::alert(p, "Firmware unavailable", why));
    }
    let wired = target.profile.driver == Driver::FocusUf2;
    if wired {
        content = content.child(caution(p,"Only for the Y-shaped Wired Neuron running Dygma firmware. Installation and recovery are untested on hardware. Back up your layout in Bazecor first."))
            .child(super::wired_guide(p));
    }
    let scanner = s.picking_scanner();
    let paired = target.profile.scanner_artifact.is_some();
    let mut actions = super::actions();
    let hosted = Package::hosted() && !scanner && (!s.install.resume || s.resuming_hosted());
    if hosted {
        actions = actions.child(controls::primary(
            p,
            "hosted-firmware",
            if s.install.resume {
                "Get matching firmware"
            } else {
                super::LATEST
            },
            true,
            State::download_package,
        ));
    }
    let label = if scanner {
        content = content.child(surface::note(
            p,
            s.install.source.clone().unwrap_or_default(),
        ));
        "Choose file for both halves"
    } else if wired {
        "Choose Neuron UF2"
    } else if paired {
        "Choose Neuron file"
    } else {
        super::FILE
    };
    content = content.child(title(
        p,
        if scanner {
            "Choose the matching firmware file for both halves."
        } else if s.install.resume {
            "Use the same firmware as before to finish the installation."
        } else if wired {
            "Install both halves here, then copy the UF2 to the Neuron."
        } else if paired {
            "First installation only. We’ll update both halves and your Neuron."
        } else {
            "Install or update KeyHoarder."
        },
    ));
    if hosted && !s.install.resume {
        content = content.child(surface::note(p, "We’ll get the right firmware for your keyboard. Choose a file only if you already have your own copy."));
    }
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
        Driver::FocusN2 => &["Read", "Halves", "Neuron", "Restore"],
        Driver::FocusUf2 => &["Save UF2", "Halves", "Copy UF2"],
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

fn action(s: &State, p: &Palette, label: &str) -> El {
    controls::primary(
        p,
        "install-action",
        label,
        s.risk_cleared(),
        State::install_stock,
    )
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

fn save_uf2(p: &Palette, s: &State) -> El {
    let enabled = !s.flash.busy() && s.risk_cleared();
    let button = controls::button(
        p,
        "save-uf2",
        "Save Neuron UF2",
        enabled,
        !s.install.uf2_saved,
    );
    if !enabled {
        button
    } else {
        button.on_press(State::save_uf2)
    }
}

fn focus(s: &State, p: &Palette, target: Target) -> El {
    use dygma::Step;
    #[cfg(target_arch = "wasm32")]
    if !dygma::web::supported() || !crate::device::web::supported() {
        return surface::alert(
            p,
            "Browser unsupported",
            "Open this page in Chrome or Edge on a computer.",
        );
    }
    let web = cfg!(target_arch = "wasm32");
    let wired = target.profile.driver == Driver::FocusUf2;
    let notice = || super::risk_notice(s, p);
    let mut content = panel();
    match &s.install.stage {
        Install::Start | Install::Stopped(_) if wired => {
            if let Install::Stopped(why) = &s.install.stage {
                content = content.child(surface::alert(p, "Installation stopped", why));
            }
            content = content.child(title(p, "Connect both halves to the Y-shaped Neuron."))
                .child(surface::note(p, "Quit Bazecor. Keep your backup and Dygma’s recovery files handy. Your layout won’t transfer automatically."))
                .child(super::wired_guide(p));
            if !s.install.uf2_saved {
                return content.child(surface::note(p,"Save the UF2 to your computer. Leave the Neuron on stock firmware until both halves are verified."))
                    .child(notice())
                    .child(row().child(save_uf2(p, s)));
            }
            content.child(caution(p, "This updates both halves if needed, then restarts the Neuron. Keep USB connected."))
                .child(notice())
                .child(row().child(action(s, p,"Install both halves")))
        }
        Install::Done(error) if wired => {
            if let Some(why) = error {
                content = content.child(surface::alert(p, "Check the Neuron connection", why));
            }
            content.child(title(p,"Both halves verified. Now install the Neuron."))
                .child(surface::note(p,"Wait for the RPI-RP2 drive. If it doesn’t appear, unplug the Neuron and hold its recessed button while reconnecting USB, then release it."))
                .child(surface::note(p,"Copy the saved Neuron UF2 to RPI-RP2. Wait for the drive to disappear and the keyboard to restart."))
                .child(super::wired_guide(p))
                .child(super::actions().child(save_uf2(p, s)).child(controls::primary(p, "wired-connect", "Connect Defy Wired", !s.flash.busy(), State::connect_installed)))
        }
        Install::Recovery(why) if wired => content
            .child(surface::alert(p, "Stop before copying the Neuron UF2", why))
            .child(super::wired_guide(p)),
        Install::Start | Install::Stopped(_) => {
            let label = if let Install::Stopped(why) = &s.install.stage {
                content = content.child(surface::alert(p, "Installation stopped", why));
                "Retry installation"
            } else {
                "Start installation"
            };
            content
                .child(title(p, "Cable both halves and switch both batteries off."))
                .child(surface::note(p, "Close Bazecor. We’ll read your layout, update both halves and the Neuron, then restore supported settings automatically."))
                .child(surface::note(p, if web {
                    "Keep this tab open and USB connected until the restore finishes."
                } else {
                    "Keep the app open and USB connected until the restore finishes."
                }))
                .child(notice())
                .child(row().child(action(s, p, label)))
        }
        Install::Progress(step) => match step {
            Step::Checking => content.child(title(p, if web {"Select your Defy in the browser"} else {"Checking keyboard…"}))
                .child(surface::note(p, "Keep keys released until prompted.")),
            Step::Reading => content.child(title(p, "Reading and verifying settings…"))
                .child(surface::note(p, "Keep keys released until prompted.")),
            Step::Key => content.child(title(p, target.keyboard.flash_instructions))
                .child(caution(p, "Confirm within 30 seconds. Installation can erase settings. Keep USB connected.")),
            Step::CheckingHalves => title(p, "Checking both halves…"),
            Step::Writing(side, done, total) => progress(p, &format!("Updating the {side} half"), *done, *total),
            Step::Restart if wired => title(p, "Both halves verified"),
            Step::Restart => title(p, "Waiting for the Neuron to restart…"),
        },
        Install::Loader(error) => {
            content = if let Some(why) = error {
                content.child(surface::alert(p, "Couldn’t connect to your Neuron", why))
            } else {
                content.child(title(p, "Both halves verified"))
            };
            content.child(surface::note(p, if web {super::CONNECT_HINT}else{"Keep only this keyboard connected."}))
                .child(notice())
                .child(row().child(action(s, p, if web {"Connect Neuron"} else {"Continue installation"})))
        }
        Install::Programming => match s.flash {
            Flash::Running {stage: current, done, total} => progress(p, stage(current), done, total),
            _ => title(p, "Connecting to your Neuron…"),
        },
        Install::Recovery(why) => content
            .child(surface::alert(p, "Check the keyboard before continuing", why))
            .child(surface::note(p, "Use the Neuron recovery button and desktop Bazecor to return to stock. A damaged half may need separate recovery.")),
        Install::Reconnecting => title(p, "Waiting for the keyboard to reconnect…"),
        Install::Restoring => title(p, "Restoring and verifying settings…"),
        Install::Reconnect(error) => {
            if let Some(why) = error {
                content = content.child(surface::alert(p, "Restore incomplete", why));
            }
            content.child(title(p, "Reconnect the same keyboard to restore settings."))
                .child(surface::note(p, "Canceling clears the settings waiting to be restored."))
                .child(row().child(action(s, p, "Connect and restore")))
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
            "Open this page in Chrome or Edge on a computer.",
        );
    }
    let mut content = panel();
    match &s.install.stage {
        Install::Start | Install::Stopped(_) => {
            if let Install::Stopped(why) = &s.install.stage {
                return content
                    .child(surface::alert(p, "Could not read the keyboard", why))
                    .child(row().child(action(s, p, "Retry connection")));
            }
            content
                .child(title(p, target.keyboard.flash_instructions))
                .child(surface::note(
                    p,
                    "Keep your Oryx layout if you plan to return to stock.",
                ))
                .child(row().child(action(s, p, "Check keyboard")))
        }
        Install::Dfu(step, done, total) => {
            let label = match step {
                Step::Identify => "Identifying the keyboard",
                Step::Compare => "Checking for changes",
                Step::Erase => "Preparing the update",
                Step::Write => "Installing firmware",
                Step::Verify => "Checking the installation",
                Step::Restart => "Restarting the keyboard",
            };
            progress(p, label, *done, *total)
        }
        Install::Confirm(data) => content
            .child(title(
                p,
                if data.is_update() {
                    "Your settings will be preserved."
                } else {
                    "KeyHoarder will start with its default layout."
                },
            ))
            .child(caution(
                p,
                "Keep USB connected until the keyboard restarts.",
            ))
            .child(super::risk_notice(s, p))
            .child(row().child(action(
                s,
                p,
                if data.is_update() {
                    "Update KeyHoarder"
                } else {
                    "Install KeyHoarder"
                },
            ))),
        Install::Recovery(why) => content
            .child(surface::alert(p, "Installation stopped", why))
            .child(surface::note(
                p,
                "If your keyboard won’t restart, use Oryx to reinstall your saved layout.",
            )),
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
            let mut buttons = super::actions();
            if crate::device::supported() {
                buttons = buttons.child(controls::primary(
                    p,
                    "dfu-connect",
                    &format!("Connect {}", target.keyboard.display_name),
                    !s.flash.busy(),
                    State::connect_installed,
                ));
            }
            content
                .child(surface::note(p, hint))
                .child(buttons.child(controls::outline(
                    p,
                    "dfu-done",
                    "Home",
                    !s.flash.busy(),
                    |s| s.go(Page::Devices),
                )))
        }
        _ => content,
    }
}
