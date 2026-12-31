use super::{bar, stage};
use crate::app::{Flash, Page, State, install::Stage as Install};
use crate::ui::components::{Icon, catalogue, controls, keyboard, surface};
use crate::ui::theme::{self, Palette};
use firmware_installer::{
    Package, Target,
    workflow::{self, Instruction, Item, Prompt},
};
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
    if let Some(pairing) = &s.install.paired {
        use firmware_installer::paired::ComponentState;
        let idle = !s.flash.busy();
        let pair = pairing.pairing();
        let mut body = panel().child(surface::note(p, tr!("nano.guide")));
        let modes = super::actions()
            .child(
                controls::button(
                    p,
                    "nano-pair",
                    tr!("nano.pair"),
                    idle && !pairing.started(),
                    pair,
                )
                .on_press(|s: &mut State, _: &mut rune::Tx| s.pair_mode(false)),
            )
            .child(
                controls::button(
                    p,
                    "nano-keep",
                    tr!("nano.keep"),
                    idle && !pairing.started(),
                    pairing.keeping(),
                )
                .on_press(|s: &mut State, _: &mut rune::Tx| s.pair_mode(true)),
            );
        body = body.child(modes);
        if pair {
            body = body.child(surface::note(p, tr!("nano.private")));
        }
        if pairing.can_download() {
            body = body.child(super::actions().child(controls::primary(
                p,
                "hosted-firmware",
                tr!("firmware.get_latest_firmware"),
                idle,
                State::download_pair,
            )));
        }
        if pairing.downloading() {
            body = body.child(surface::note(
                p,
                tr!("firmware.downloading_and_checking_firmware"),
            ));
        }
        if pairing.has_files() {
            body = body
                .child(surface::note(p, pairing.board.flash_instructions).key("flash-instructions"))
                .child(super::risk_notice(s, p));
        }
        for (i, state) in pairing.components() {
            let copied = matches!(state, ComponentState::Copied);
            let side = super::half_name(i == 0);
            let mut actions = super::actions();
            if matches!(state, ComponentState::Missing) {
                let label = format!("{} · {}", side, tr!("firmware.choose_a_file"));
                actions = actions.child(
                    controls::button(p, format!("nano-choose-{i}"), &label, idle, false).on_press(
                        move |s: &mut State, tx: &mut rune::Tx| s.choose_component(i, tx),
                    ),
                );
            } else {
                let enabled = idle && s.risk_cleared() && pairing.ready();
                let copy = format!("{} · {}", tr!("install.copy_uf2"), side);
                let save = format!("{} · {}", tr!("install.save_uf2"), side);
                actions = actions
                    .child(
                        controls::button(p, format!("nano-install-{i}"), &copy, enabled, !copied)
                            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                s.install_pair(i, false, tx)
                            }),
                    )
                    .child(
                        controls::button(p, format!("nano-save-{i}"), &save, enabled, false)
                            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                s.install_pair(i, true, tx)
                            }),
                    );
                if copied || matches!(state, ComponentState::Saved) {
                    actions = actions.child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(6.)
                            .child(Icon::Check.draw(p.good, 16.))
                            .child(surface::note(p, if copied { copy } else { save }).shrink()),
                    );
                }
            }
            body = body.child(actions);
        }
        if !idle && !pairing.downloading() {
            body = body.child(surface::note(
                p,
                tr!("install.keep_usb_connected_until_the_keyboard_restarts"),
            ));
        }
        if let Some(reason) = &pairing.error {
            body = body.child(surface::alert(p, tr!("firmware.update_failed"), reason));
        }
        body = body.child(surface::note(p, tr!("nano.manual")));
        content = content.child(surface::card(p, pairing.board.display_name, body));
    } else if let Some(target) = s.install.target {
        let body = match &s.install.stage {
            Install::Fetching => surface::note(p, tr!("install.loading_and_verifying_firmware")),
            Install::Source(error) => source(s, p, target, error.as_deref()),
            _ => guide(s, p, target),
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
            card = card.child(steps(p, target, &s.install.stage));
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
    use workflow::FilePrompt::*;
    if let Some(manual) = workflow::plan(target).manual {
        content = content
            .child(caution(p, prompt(manual.warning)))
            .child(super::manual_guide(p, manual));
    }
    let Some(prompt) = s.file_prompt(target) else {
        return content;
    };
    let subsequent = s.selecting_more_files();
    let mut actions = super::actions();
    let hosted = Package::hosted() && !subsequent && (!s.install.resume || s.resuming_hosted());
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
    if subsequent {
        content = content.child(surface::note(
            p,
            s.install.source.clone().unwrap_or_default(),
        ));
    }
    let (label, description) = match prompt {
        Shared => (
            tr!("install.choose_file_for_both_halves"),
            tr!("install.choose_the_matching_firmware_file_for_both"),
        ),
        ControllerUf2 => (
            tr!("install.choose_neuron_uf2"),
            tr!("install.install_both_halves_here_then_copy_the"),
        ),
        Controller => (
            tr!("install.choose_neuron_file"),
            tr!("install.first_installation_only_we_ll_update_both"),
        ),
        Standard => (
            tr!("firmware.choose_a_file"),
            tr!("install.install_or_update"),
        ),
    };
    content = content.child(title(
        p,
        if s.install.resume && !subsequent {
            tr!("install.use_the_same_firmware_as_before_to")
        } else {
            description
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
    if subsequent {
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

fn steps(p: &Palette, target: Target, current: &Install) -> El {
    let Some(active) = current.active() else {
        return el().h(1.).w_full().fill(p.line);
    };
    let labels = workflow::plan(target)
        .steps
        .iter()
        .map(|instruction| match instruction {
            Instruction::Read => tr!("install.read"),
            Instruction::Scanners => tr!("install.halves"),
            Instruction::Controller => tr!("install.neuron"),
            Instruction::Restore => tr!("install.restore"),
            Instruction::Save => tr!("install.save_uf2"),
            Instruction::Copy => tr!("install.copy_uf2"),
            Instruction::Check => tr!("install.check"),
            Instruction::Install => tr!("install.install"),
            Instruction::Connect => tr!("devices.connect"),
        });
    let mut strip = row().w_full().gap(8.);
    for (i, label) in labels.enumerate() {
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
                .child(text(label).font(theme::SMALL).color(ink))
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

pub(super) fn prompt(key: Prompt) -> &'static str {
    match key {
        Prompt::WiredGuide => tr!("firmware.wired_installation_and_recovery_guide"),
        Prompt::WiredUpdate => tr!("firmware.update_the_wired_neuron_by_copying_its"),
        Prompt::WiredWarning => tr!("install.only_for_the_y_shaped_wired_neuron"),
        Prompt::ReadFailed => tr!("install.could_not_read_the_keyboard"),
        Prompt::RetryConnection => tr!("install.retry_connection"),
        Prompt::Stopped => tr!("install.installation_stopped"),
        Prompt::CableBoth => tr!("install.connect_both_halves_to_the_y_shaped"),
        Prompt::KeepBackup => tr!("install.quit_bazecor_keep_your_backup_and_dygma"),
        Prompt::WindowsSerial => tr!("install.windows_serial"),
        Prompt::PrepareScanners => tr!("install.this_updates_both_halves_if_needed_then"),
        Prompt::InstallScanners => tr!("install.install_both_halves"),
        Prompt::SaveFirst => tr!("install.save_the_uf2_to_your_computer_leave"),
        Prompt::KeepLayout => tr!("install.keep_your_oryx_layout_if_you_plan"),
        Prompt::Check => tr!("install.check_keyboard"),
        Prompt::CableAndPower => tr!("install.cable_both_halves_and_switch_both_batteries"),
        Prompt::AutomaticBackup => tr!("install.close_bazecor_we_ll_read_your_layout"),
        Prompt::StayInTab => tr!("install.keep_this_tab_open_and_usb_connected"),
        Prompt::StayInApp => tr!("install.keep_the_app_open_and_usb_connected"),
        Prompt::Retry => tr!("install.retry_installation"),
        Prompt::Start => tr!("install.start_installation"),
        Prompt::ChooseDevice => tr!("install.select_your_defy_in_the_browser"),
        Prompt::Checking => tr!("install.checking_keyboard"),
        Prompt::ReleaseKeys => tr!("install.keep_keys_released_until_prompted"),
        Prompt::Reading => tr!("install.reading_and_verifying_settings"),
        Prompt::ConfirmKey => tr!("install.confirm_within_30_seconds_installation_can_erase"),
        Prompt::CheckingScanners => tr!("install.checking_both_halves"),
        Prompt::ScannersVerified => tr!("install.both_halves_verified"),
        Prompt::RestartingController => tr!("install.waiting_for_the_neuron_to_restart"),
        Prompt::ControllerFailed => tr!("install.couldn_t_connect_to_your_neuron"),
        Prompt::SelectController => tr!("firmware.select_your_neuron_in_the_browser_to"),
        Prompt::DisconnectOthers => tr!("install.keep_only_this_keyboard_connected"),
        Prompt::ConnectController => tr!("install.connect_neuron"),
        Prompt::Proceed => tr!("install.continue_installation"),
        Prompt::Reconnecting => tr!("install.waiting_for_the_keyboard_to_reconnect"),
        Prompt::Restoring => tr!("install.restoring_and_verifying_settings"),
        Prompt::RestoreFailed => tr!("install.restore_incomplete"),
        Prompt::ReconnectSame => tr!("install.reconnect_the_same_keyboard_to_restore_settings"),
        Prompt::CancelClears => tr!("install.canceling_clears_the_settings_waiting_to_be"),
        Prompt::ConnectRestore => tr!("install.connect_and_restore"),
        Prompt::Identify => tr!("install.identifying_the_keyboard"),
        Prompt::Compare => tr!("install.checking_for_changes"),
        Prompt::Erase => tr!("install.preparing_the_update"),
        Prompt::Write => tr!("install.installing_firmware"),
        Prompt::Verify => tr!("install.checking_the_installation"),
        Prompt::Restart => tr!("install.restarting_the_keyboard"),
        Prompt::Preserve => tr!("install.your_settings_will_be_preserved"),
        Prompt::Defaults => tr!("install.default_layout"),
        Prompt::KeepConnected => tr!("install.keep_usb_connected_until_the_keyboard_restarts"),
        Prompt::Update => tr!("install.update_firmware_action"),
        Prompt::Install => tr!("install.install_firmware_action"),
        Prompt::StopCopy => tr!("install.stop_before_copying_the_neuron_uf2"),
        Prompt::RecoverLoader => tr!("install.if_your_keyboard_won_t_restart_use"),
        Prompt::CheckConnection => tr!("install.check_the_keyboard_before_continuing"),
        Prompt::RecoverController => tr!("install.use_the_neuron_recovery_button_and_desktop"),
        Prompt::CheckController => tr!("install.check_the_neuron_connection"),
        Prompt::InstallController => tr!("install.both_halves_verified_now_install_the_neuron"),
        Prompt::WaitDrive => tr!("install.wait_for_the_rpi_rp2_drive_if"),
        Prompt::CopyImage => tr!("install.copy_the_saved_neuron_uf2_to_rpi"),
        Prompt::Verified => tr!("install.firmware_verified"),
        Prompt::NotConnected => tr!("install.keyboard_not_connected"),
    }
}

fn guide(s: &State, p: &Palette, target: Target) -> El {
    #[cfg(target_arch = "wasm32")]
    if !workflow::supported(target, crate::device::web::supported()) {
        return surface::alert(
            p,
            tr!("install.browser_unsupported"),
            tr!("install.open_this_page_in_chrome_or_edge"),
        );
    }
    let mut content = panel();
    for item in workflow::guide(target, &s.install.stage, s.install.uf2_saved) {
        if matches!(item, Item::Windows(_))
            && crate::platform::current() != crate::platform::Os::Windows
        {
            continue;
        }
        let child = match item {
            Item::Title(id) => title(p, prompt(id)),
            Item::Instructions => title(p, target.keyboard.flash_instructions),
            Item::Note(id) => surface::note(p, prompt(id)),
            Item::Windows(id) => caution(p, prompt(id)),
            Item::Caution(id) => caution(p, prompt(id)),
            Item::Alert(id, why) => surface::alert(p, prompt(id), why),
            Item::Link(manual) => super::manual_guide(p, manual),
            Item::Risk => super::risk_notice(s, p),
            Item::Continue(id) => row().child(action(s, p, prompt(id))),
            Item::Save => row().child(save_uf2(p, s)),
            Item::Copy => super::actions()
                .child(save_uf2(p, s))
                .child(controls::primary(
                    p,
                    "wired-connect",
                    tr!("install.connect_defy_wired"),
                    !s.flash.busy(),
                    State::connect_installed,
                )),
            Item::Progress(id, done, total) => progress(p, prompt(id), done, total),
            Item::Scanner(side, done, total) => progress(
                p,
                &tr!(
                    "install.updating_the_side_half",
                    side = super::half_name(side == "left")
                ),
                done,
                total,
            ),
            Item::Programming => match s.flash {
                Flash::Running {
                    stage: current,
                    done,
                    total,
                } => progress(p, stage(current), done, total),
                _ => title(p, tr!("install.connecting_to_your_neuron")),
            },
            Item::Finish => {
                let hint = if cfg!(target_arch = "wasm32") {
                    tr!("install.select_the_restarted_keyboard_in_the_browser")
                } else if crate::device::usb_supported() {
                    tr!("install.connect_the_restarted_keyboard_to_open_your")
                } else {
                    tr!("install.open_website")
                };
                let mut buttons = super::actions();
                if crate::device::usb_supported() {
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
                col()
                    .gap(14.)
                    .child(surface::note(p, hint))
                    .child(buttons.child(controls::outline(
                        p,
                        "dfu-done",
                        tr!("ui.close"),
                        !s.flash.busy(),
                        |s| s.go(Page::Layout),
                    )))
            }
        };
        content = content.child(child);
    }
    content
}
