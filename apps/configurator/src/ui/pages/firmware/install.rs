use super::{bar, stage};
use crate::app::{Flash, Page, State, install::Stage as Install};
use crate::ui::components::{catalogue, controls, keyboard, surface};
use crate::ui::theme::{self, Palette};
use firmware_installer::{Driver, Package, Target, dfu, dygma};
use rune::{El, col, el, row, text};

fn needs_cancel(s: &State) -> bool {
    s.install.resume || matches!(s.install.stage, Install::Loader(_) | Install::Reconnect(_))
}

pub fn dismiss_install(s: &mut State) {
    if !s.flash.busy() && !needs_cancel(s) {
        s.go(Page::Layout);
    }
}

pub fn install_navigation(s: &State, p: &Palette) -> El {
    let label = if needs_cancel(s) {
        tr!("install.cancel_and_clear")
    } else if s.install.selected() || s.ui.model_brand.is_some() {
        tr!("devices.back")
    } else {
        tr!("ui.close")
    };
    controls::outline(p, "stock-back", label, !s.flash.busy(), |s| {
        if s.install.selected() {
            s.cancel_install();
        } else if !catalogue::back(s) {
            s.go(Page::Layout);
        }
    })
}

pub fn first_install(s: &State, p: &Palette) -> El {
    let mut content = col().w_full().gap(16.);
    if let Some(nano) = &s.install.nano {
        let idle = !s.flash.busy();
        let pair = nano.pairing.is_some();
        let mut body = panel().child(surface::note(p, tr!("nano.guide")));
        let modes = super::actions()
            .child(
                controls::button(
                    p,
                    "nano-pair",
                    tr!("nano.pair"),
                    idle && !nano.started(),
                    pair,
                )
                .on_press(|s: &mut State, _: &mut rune::Tx| s.nano_mode(false)),
            )
            .child(
                controls::button(
                    p,
                    "nano-keep",
                    tr!("nano.keep"),
                    idle && !nano.started(),
                    nano.keep,
                )
                .on_press(|s: &mut State, _: &mut rune::Tx| s.nano_mode(true)),
            );
        body = body.child(modes);
        if pair {
            body = body.child(surface::note(p, tr!("nano.private")));
        }
        if Package::hosted() && !nano.started() && nano.images.iter().any(Option::is_none) {
            body = body.child(super::actions().child(controls::primary(
                p,
                "hosted-firmware",
                tr!("firmware.get_latest_firmware"),
                idle,
                State::download_nano,
            )));
        }
        if nano.fetching {
            body = body.child(surface::note(
                p,
                tr!("firmware.downloading_and_checking_firmware"),
            ));
        }
        if nano.images.iter().any(Option::is_some) {
            body = body
                .child(surface::note(p, nano.board.flash_instructions).key("flash-instructions"))
                .child(super::risk_notice(s, p));
        }
        for i in [1, 0] {
            let side = super::half_name(i == 0);
            let mut actions = super::actions();
            if nano.images[i].is_none() {
                let label = format!("{} · {}", side, tr!("firmware.choose_a_file"));
                actions = actions.child(
                    controls::button(p, format!("nano-choose-{i}"), &label, idle, false)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.choose_nano(i, tx)),
                );
            } else {
                let enabled = idle && s.risk_cleared() && (pair || nano.keep);
                let copy = format!("{} · {}", tr!("install.copy_uf2"), side);
                let save = format!("{} · {}", tr!("install.save_uf2"), side);
                actions = actions
                    .child(
                        controls::button(
                            p,
                            format!("nano-install-{i}"),
                            &copy,
                            enabled,
                            !nano.copied[i],
                        )
                        .on_press(
                            move |s: &mut State, tx: &mut rune::Tx| s.install_nano(i, false, tx),
                        ),
                    )
                    .child(
                        controls::button(p, format!("nano-save-{i}"), &save, enabled, false)
                            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                s.install_nano(i, true, tx)
                            }),
                    );
                if nano.copied[i] || nano.saved[i] {
                    actions = actions.child(surface::note(
                        p,
                        format!("✓ {}", if nano.copied[i] { copy } else { save }),
                    ));
                }
            }
            body = body.child(actions);
        }
        if !idle && !nano.fetching {
            body = body.child(surface::note(
                p,
                tr!("install.keep_usb_connected_until_the_keyboard_restarts"),
            ));
        }
        if let Some(reason) = &nano.error {
            body = body.child(surface::alert(p, tr!("firmware.update_failed"), reason));
        }
        body = body.child(surface::note(p, tr!("nano.manual")));
        content = content.child(surface::card(p, nano.board.display_name, body));
    } else if let Some(target) = s.install.target {
        let body = match &s.install.stage {
            Install::Fetching => surface::note(p, tr!("install.loading_and_verifying_firmware")),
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
        card = card.child(body);
        if !s.flash.busy()
            && matches!(
                s.install.stage,
                Install::Source(_)
                    | Install::Loader(Some(_))
                    | Install::Done(Some(_))
                    | Install::Stopped(_)
            )
        {
            card = card.children(crate::ui::linux::setup(p, "install-linux-setup"));
        }
        content = content.child(surface::card(p, "", card));
    } else {
        content = content.child(surface::note(
            p,
            tr!("install.this_installer_is_experimental_connect_one_keyboard"),
        ));
        content = catalogue::choices(s, p, content, catalogue::Mode::Install);
    }
    super::super::scrolling(p, "install-body", content)
}

fn source(s: &State, p: &Palette, target: Target, error: Option<&str>) -> El {
    let mut content = panel();
    if let Some(why) = error {
        content = content.child(surface::alert(p, tr!("install.firmware_unavailable"), why));
    }
    let wired = target.profile.driver == Driver::FocusUf2;
    if wired {
        content = content
            .child(caution(
                p,
                tr!("install.only_for_the_y_shaped_wired_neuron"),
            ))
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
                tr!("install.get_matching_firmware")
            } else {
                tr!("firmware.get_latest_firmware")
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
        tr!("install.choose_file_for_both_halves")
    } else if wired {
        tr!("install.choose_neuron_uf2")
    } else if paired {
        tr!("install.choose_neuron_file")
    } else {
        tr!("firmware.choose_a_file")
    };
    content = content.child(title(
        p,
        if scanner {
            tr!("install.choose_the_matching_firmware_file_for_both")
        } else if s.install.resume {
            tr!("install.use_the_same_firmware_as_before_to")
        } else if wired {
            tr!("install.install_both_halves_here_then_copy_the")
        } else if paired {
            tr!("install.first_installation_only_we_ll_update_both")
        } else {
            tr!("install.install_or_update")
        },
    ));
    if hosted && !s.install.resume {
        content = content.child(surface::note(
            p,
            tr!("install.we_ll_get_the_right_firmware_for"),
        ));
    }
    actions = actions.child(
        controls::button(p, "local-firmware", label, true, !hosted).on_press(State::choose_part),
    );
    if scanner {
        let resume = s.install.resume;
        actions = actions.child(controls::outline(
            p,
            "reset-source",
            tr!("install.start_over"),
            true,
            move |s| s.select_install(target, resume),
        ));
    }
    content.child(actions)
}

fn steps(p: &Palette, driver: Driver, current: &Install) -> El {
    let labels: &[&str] = match driver {
        Driver::FocusN2 => &[
            tr!("install.read"),
            tr!("install.halves"),
            tr!("install.neuron"),
            tr!("install.restore"),
        ],
        Driver::FocusUf2 => &[
            tr!("install.save_uf2"),
            tr!("install.halves"),
            tr!("install.copy_uf2"),
        ],
        Driver::Stm32Dfu => &[
            tr!("install.check"),
            tr!("install.install"),
            tr!("devices.connect"),
        ],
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
        .child(surface::note(p, tr!("install.keep_usb_connected")))
}

fn save_uf2(p: &Palette, s: &State) -> El {
    let enabled = !s.flash.busy() && s.risk_cleared();
    let button = controls::button(
        p,
        "save-uf2",
        tr!("install.save_neuron_uf2"),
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
            tr!("install.browser_unsupported"),
            tr!("install.open_this_page_in_chrome_or_edge"),
        );
    }
    let web = cfg!(target_arch = "wasm32");
    let wired = target.profile.driver == Driver::FocusUf2;
    let notice = || super::risk_notice(s, p);
    let mut content = panel();
    match &s.install.stage {
        Install::Start | Install::Stopped(_) if wired => {
            if let Install::Stopped(why) = &s.install.stage {
                content =
                    content.child(surface::alert(p, tr!("install.installation_stopped"), why));
            }
            content = content
                .child(title(p, tr!("install.connect_both_halves_to_the_y_shaped")))
                .child(surface::note(
                    p,
                    tr!("install.quit_bazecor_keep_your_backup_and_dygma"),
                ))
                .child(super::wired_guide(p));
            if !s.install.uf2_saved {
                return content
                    .child(surface::note(
                        p,
                        tr!("install.save_the_uf2_to_your_computer_leave"),
                    ))
                    .child(notice())
                    .child(row().child(save_uf2(p, s)));
            }
            content
                .child(caution(
                    p,
                    tr!("install.this_updates_both_halves_if_needed_then"),
                ))
                .child(notice())
                .child(row().child(action(s, p, tr!("install.install_both_halves"))))
        }
        Install::Done(error) if wired => {
            if let Some(why) = error {
                content = content.child(surface::alert(
                    p,
                    tr!("install.check_the_neuron_connection"),
                    why,
                ));
            }
            content
                .child(title(
                    p,
                    tr!("install.both_halves_verified_now_install_the_neuron"),
                ))
                .child(surface::note(
                    p,
                    tr!("install.wait_for_the_rpi_rp2_drive_if"),
                ))
                .child(surface::note(
                    p,
                    tr!("install.copy_the_saved_neuron_uf2_to_rpi"),
                ))
                .child(super::wired_guide(p))
                .child(
                    super::actions()
                        .child(save_uf2(p, s))
                        .child(controls::primary(
                            p,
                            "wired-connect",
                            tr!("install.connect_defy_wired"),
                            !s.flash.busy(),
                            State::connect_installed,
                        )),
                )
        }
        Install::Recovery(why) if wired => content
            .child(surface::alert(
                p,
                tr!("install.stop_before_copying_the_neuron_uf2"),
                why,
            ))
            .child(super::wired_guide(p)),
        Install::Start | Install::Stopped(_) => {
            let label = if let Install::Stopped(why) = &s.install.stage {
                content =
                    content.child(surface::alert(p, tr!("install.installation_stopped"), why));
                tr!("install.retry_installation")
            } else {
                tr!("install.start_installation")
            };
            content
                .child(title(
                    p,
                    tr!("install.cable_both_halves_and_switch_both_batteries"),
                ))
                .child(surface::note(
                    p,
                    tr!("install.close_bazecor_we_ll_read_your_layout"),
                ))
                .child(surface::note(
                    p,
                    if web {
                        tr!("install.keep_this_tab_open_and_usb_connected")
                    } else {
                        tr!("install.keep_the_app_open_and_usb_connected")
                    },
                ))
                .child(notice())
                .child(row().child(action(s, p, label)))
        }
        Install::Progress(step) => match step {
            Step::Checking => content
                .child(title(
                    p,
                    if web {
                        tr!("install.select_your_defy_in_the_browser")
                    } else {
                        tr!("install.checking_keyboard")
                    },
                ))
                .child(surface::note(
                    p,
                    tr!("install.keep_keys_released_until_prompted"),
                )),
            Step::Reading => content
                .child(title(p, tr!("install.reading_and_verifying_settings")))
                .child(surface::note(
                    p,
                    tr!("install.keep_keys_released_until_prompted"),
                )),
            Step::Key => content
                .child(title(p, target.keyboard.flash_instructions))
                .child(caution(
                    p,
                    tr!("install.confirm_within_30_seconds_installation_can_erase"),
                )),
            Step::CheckingHalves => title(p, tr!("install.checking_both_halves")),
            Step::Writing(side, done, total) => progress(
                p,
                &tr!(
                    "install.updating_the_side_half",
                    side = super::half_name(*side == "left")
                ),
                *done,
                *total,
            ),
            Step::Restart if wired => title(p, tr!("install.both_halves_verified")),
            Step::Restart => title(p, tr!("install.waiting_for_the_neuron_to_restart")),
        },
        Install::Loader(error) => {
            content = if let Some(why) = error {
                content.child(surface::alert(
                    p,
                    tr!("install.couldn_t_connect_to_your_neuron"),
                    why,
                ))
            } else {
                content.child(title(p, tr!("install.both_halves_verified")))
            };
            content
                .child(surface::note(
                    p,
                    if web {
                        tr!("firmware.select_your_neuron_in_the_browser_to")
                    } else {
                        tr!("install.keep_only_this_keyboard_connected")
                    },
                ))
                .child(notice())
                .child(row().child(action(
                    s,
                    p,
                    if web {
                        tr!("install.connect_neuron")
                    } else {
                        tr!("install.continue_installation")
                    },
                )))
        }
        Install::Programming => match s.flash {
            Flash::Running {
                stage: current,
                done,
                total,
            } => progress(p, stage(current), done, total),
            _ => title(p, tr!("install.connecting_to_your_neuron")),
        },
        Install::Recovery(why) => content
            .child(surface::alert(
                p,
                tr!("install.check_the_keyboard_before_continuing"),
                why,
            ))
            .child(surface::note(
                p,
                tr!("install.use_the_neuron_recovery_button_and_desktop"),
            )),
        Install::Reconnecting => title(p, tr!("install.waiting_for_the_keyboard_to_reconnect")),
        Install::Restoring => title(p, tr!("install.restoring_and_verifying_settings")),
        Install::Reconnect(error) => {
            if let Some(why) = error {
                content = content.child(surface::alert(p, tr!("install.restore_incomplete"), why));
            }
            content
                .child(title(
                    p,
                    tr!("install.reconnect_the_same_keyboard_to_restore_settings"),
                ))
                .child(surface::note(
                    p,
                    tr!("install.canceling_clears_the_settings_waiting_to_be"),
                ))
                .child(row().child(action(s, p, tr!("install.connect_and_restore"))))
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
            tr!("install.browser_unsupported"),
            tr!("install.open_this_page_in_chrome_or_edge"),
        );
    }
    let mut content = panel();
    match &s.install.stage {
        Install::Start | Install::Stopped(_) => {
            if let Install::Stopped(why) = &s.install.stage {
                return content
                    .child(surface::alert(
                        p,
                        tr!("install.could_not_read_the_keyboard"),
                        why,
                    ))
                    .child(row().child(action(s, p, tr!("install.retry_connection"))));
            }
            content
                .child(title(p, target.keyboard.flash_instructions))
                .child(surface::note(
                    p,
                    tr!("install.keep_your_oryx_layout_if_you_plan"),
                ))
                .child(row().child(action(s, p, tr!("install.check_keyboard"))))
        }
        Install::Dfu(step, done, total) => {
            let label = match step {
                Step::Identify => tr!("install.identifying_the_keyboard"),
                Step::Compare => tr!("install.checking_for_changes"),
                Step::Erase => tr!("install.preparing_the_update"),
                Step::Write => tr!("install.installing_firmware"),
                Step::Verify => tr!("install.checking_the_installation"),
                Step::Restart => tr!("install.restarting_the_keyboard"),
            };
            progress(p, label, *done, *total)
        }
        Install::Confirm(data) => content
            .child(title(
                p,
                if data.is_update() {
                    tr!("install.your_settings_will_be_preserved")
                } else {
                    tr!("install.default_layout")
                },
            ))
            .child(caution(
                p,
                tr!("install.keep_usb_connected_until_the_keyboard_restarts"),
            ))
            .child(super::risk_notice(s, p))
            .child(row().child(action(
                s,
                p,
                if data.is_update() {
                    tr!("install.update_firmware_action")
                } else {
                    tr!("install.install_firmware_action")
                },
            ))),
        Install::Recovery(why) => content
            .child(surface::alert(p, tr!("install.installation_stopped"), why))
            .child(surface::note(
                p,
                tr!("install.if_your_keyboard_won_t_restart_use"),
            )),
        Install::Done(error) => {
            content = content.child(title(p, tr!("install.firmware_verified")));
            if let Some(why) = error {
                content = content.child(surface::alert(
                    p,
                    tr!("install.keyboard_not_connected"),
                    why,
                ));
            }
            let hint = if cfg!(target_arch = "wasm32") {
                tr!("install.select_the_restarted_keyboard_in_the_browser")
            } else if crate::device::supported() {
                tr!("install.connect_the_restarted_keyboard_to_open_your")
            } else {
                tr!("install.open_website")
            };
            let mut buttons = super::actions();
            if crate::device::supported() {
                buttons = buttons.child(controls::primary(
                    p,
                    "dfu-connect",
                    &tr!(
                        "install.connect_keyboard",
                        keyboard = target.keyboard.display_name
                    ),
                    !s.flash.busy(),
                    State::connect_installed,
                ));
            }
            content
                .child(surface::note(p, hint))
                .child(buttons.child(controls::outline(
                    p,
                    "dfu-done",
                    tr!("ui.close"),
                    !s.flash.busy(),
                    |s| s.go(Page::Layout),
                )))
        }
        _ => content,
    }
}
