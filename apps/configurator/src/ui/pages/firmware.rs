//! Firmware Update: what is running, and installing an image through the loader.

use crate::app::{FirmwareStatus, Flash, Keyboard, State, flash::HalvesStatus};
use crate::ui::components::{controls, surface};
use crate::ui::theme::{self, Palette};
use config_protocol::{Link, Side};
use dygma_neuron_loader::Stage;
use firmware_installer::dygma::halves;
use rune::{El, col, row, text};

fn stage(stage: Stage) -> &'static str {
    match stage {
        Stage::Loader => tr!("firmware.checking_your_keyboard"),
        Stage::Radio => tr!("firmware.checking_compatibility"),
        Stage::Erase => tr!("install.preparing_the_update"),
        Stage::Write => tr!("install.installing_firmware"),
        Stage::Verify => tr!("install.checking_the_installation"),
        Stage::Start => tr!("firmware.restarting_your_keyboard"),
    }
}

fn half_name(left: bool) -> &'static str {
    if left {
        tr!("battery.left_half")
    } else {
        tr!("battery.right_half")
    }
}

fn half(side: halves::Side, step: halves::Step) -> (String, usize, usize) {
    use halves::{Side, Step};
    let name = half_name(side == Side::Left);
    let (words, done, total) = match step {
        Step::Checking => (tr!("firmware.checking"), 0, 1),
        Step::Writing { done, total } => (tr!("firmware.updating"), done, total),
        Step::Verifying => (tr!("firmware.verifying"), 1, 1),
        Step::Current => {
            return (
                tr!(
                    "firmware.skipped_the_name_half_already_matched",
                    name = name
                ),
                1,
                1,
            );
        }
        Step::Updated => (tr!("firmware.updated"), 1, 1),
    };
    let percent = match step {
        Step::Writing { done, total } => format!(" · {}%", done * 100 / total.max(1)),
        _ => String::new(),
    };
    (
        tr!(
            "firmware.words_the_name_half_percent",
            words = words,
            name = name,
            percent = percent
        ),
        done,
        total,
    )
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
    text(tr!("firmware.wired_installation_and_recovery_guide"))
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
            text(tr!(
                "firmware.experimental_firmware_installation_and_recovery_have_not"
            ))
            .font(theme::STRONG)
            .color(p.warn)
            .wrap()
            .w_full(),
        );
    }
    notice = notice
        .child(
            text(tr!(
                "firmware.flashing_can_erase_settings_or_permanently_damage"
            ))
            .font(theme::BODY)
            .color(p.text)
            .wrap()
            .w_full(),
        )
        .child(
            text(tr!("firmware.read_the_disclaimer"))
                .key("firmware-disclaimer")
                .font(theme::STRONG)
                .color(if p.dark { p.accent_soft } else { p.accent })
                .focusable(true)
                .hover_brightness(1.15)
                .self_start()
                .href("https://github.com/mbwilding/KeyHoarder/blob/main/DISCLAIMER.md"),
        );
    if s.needs_acknowledgement() {
        let label = tr!("firmware.i_accept_the_risks_of_flashing_firmware");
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
            text(tr!("firmware.by_continuing_you_accept_these_risks"))
                .font(theme::STRONG)
                .color(p.text)
                .wrap()
                .w_full(),
        )
    }
}

fn update(s: &State, p: &Palette) -> El {
    let note = |words: &str| surface::note(p, words.to_owned());
    if let Some(board) = s
        .ready()
        .and_then(|kb| kb.layout)
        .filter(|board| firmware_installer::uf2::halves(board).is_some())
    {
        let clean =
            !s.flash.busy() && !s.saving && !s.discarding && s.ready().is_some_and(|kb| !kb.dirty);
        return col()
            .gap(12.)
            .child(
                note(if clean {
                    board.flash_instructions
                } else {
                    tr!("firmware.save_or_discard_your_changes_before_updating")
                })
                .key("flash-instructions"),
            )
            .child(row().child(controls::primary(
                p,
                "firmware-nano",
                &format!("{} · UF2", tr!("devices.install_firmware")),
                clean,
                move |s| s.open_nano(board),
            )));
    }
    if s.ready().and_then(|kb| kb.layout).is_some_and(|board| {
        board.firmware.iter().any(|f| {
            f.first_install
                .is_some_and(|i| i.driver == firmware_installer::Driver::FocusUf2)
        })
    }) {
        return col()
            .gap(10.)
            .child(controls::experimental(p))
            .child(risk_notice(s, p))
            .children(s.risk_cleared().then(|| {
                note(tr!("firmware.update_the_wired_neuron_by_copying_its"))
                    .key("flash-instructions")
            }))
            .child(wired_guide(p));
    }
    if s.dfu_target().is_some() {
        let ready =
            !s.flash.busy() && !s.saving && !s.discarding && s.ready().is_some_and(|kb| !kb.dirty);
        return col()
            .gap(12.)
            .child(note(if ready {
                tr!("firmware.the_usb_update_preserves_your_saved_settings")
            } else {
                tr!("firmware.save_or_discard_your_changes_before_updating")
            }))
            .child(row().child(controls::primary(
                p,
                "firmware-dfu",
                tr!("firmware.continue_to_usb_update"),
                ready,
                State::open_dfu,
            )));
    }
    let instructions = s.ready().and_then(|kb| kb.layout).map(|board| {
        if s.confirm_on_right() {
            tr!("firmware.tap_the_top_right_key_on_the")
        } else {
            board.flash_instructions
        }
    });
    if !s.supports_flash() && !s.flash.busy() {
        return match instructions {
            None => match &s.flash {
                Flash::Failed(why) => {
                    surface::alert(p, tr!("firmware.update_failed"), why).key("flash-failed")
                }
                _ => note(tr!(
                    "firmware.connect_a_supported_keyboard_to_install_firmware"
                )),
            },
            Some(words) => col()
                .gap(8.0)
                .child(note(tr!("firmware.use_an_external_tool_to_install_the")))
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
                tr!("firmware.back_to_keyboard"),
                true,
                |s| s.go(crate::app::Page::Layout),
            ))),
        Flash::Idle | Flash::Failed(_) => {
            if let Flash::Failed(why) = &s.flash {
                card = card.child(
                    surface::alert(p, tr!("firmware.update_failed"), why).key("flash-failed"),
                );
            }
            if !clean {
                return card.child(note(tr!(
                    "firmware.save_or_discard_your_changes_before_updating_alt"
                )));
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
                            tr!("firmware.update_halves")
                        } else {
                            tr!("firmware.check_and_update_halves")
                        };
                        actions = actions.child(controls::primary(
                            p,
                            "firmware-halves",
                            label,
                            true,
                            State::hosted_halves,
                        ));
                    }
                    tr!("firmware.connect_both_halves_by_cable_the_installer")
                }
                FirmwareStatus::Update(_) => {
                    if online {
                        actions = actions.child(controls::primary(
                            p,
                            "firmware-hosted",
                            if skip_halves {
                                tr!("firmware.update_neuron")
                            } else {
                                tr!("firmware.get_latest_firmware")
                            },
                            true,
                            State::hosted_update,
                        ));
                    }
                    if skip_halves {
                        tr!("firmware.only_the_neuron_needs_an_update_your")
                    } else {
                        tr!("firmware.update_the_neuron_first_after_it_restarts")
                    }
                }
                FirmwareStatus::Checking => {
                    tr!("firmware.wait_for_the_neuron_version_check_before")
                }
                _ => {
                    if online && !s.simulated() && kb.firmware_status != FirmwareStatus::Failed {
                        actions = actions.child(controls::outline(
                            p,
                            "firmware-refresh",
                            tr!("firmware.check_again"),
                            true,
                            State::check_firmware,
                        ));
                    }
                    if kb.firmware_status == FirmwareStatus::Current {
                        tr!("firmware.no_automatic_update_available_choose_a_file")
                    } else {
                        tr!("firmware.the_neuron_version_must_match_this_release")
                    }
                }
            };
            card.child(note(instruction))
                .child(
                    note(tr!("firmware.you_ll_confirm_on_the_keyboard_before"))
                        .key("flash-instructions"),
                )
                .child(
                    actions.child(
                        controls::button(
                            p,
                            "firmware-choose",
                            tr!("firmware.choose_a_file"),
                            true,
                            !online,
                        )
                        .on_press(State::open_firmware),
                    ),
                )
        }
        Flash::Downloading => card.child(note(tr!("firmware.downloading_and_checking_firmware"))),
        Flash::CheckingNeuron => card.child(note(tr!("firmware.verifying_the_connected_neuron"))),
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
                tr!("firmware.save_or_discard_your_changes_before_updating_alt")
            } else if let Some(reason) = s.flash_blocker() {
                reason
            } else if s.updating_halves() {
                tr!("firmware.keep_both_halves_cabled_typing_will_pause")
            } else if s.next_halves.is_some() {
                tr!("firmware.keep_usb_connected_after_the_neuron_restarts")
            } else {
                tr!("firmware.keep_your_keyboard_connected_typing_will_pause")
            }));
            if let Some(words) = instructions
                && s.flash_blocker().is_none()
            {
                card = card.child(
                    note(&tr!("firmware.wait_for_the_prompt_words", words = words))
                        .key("flash-instructions"),
                );
            }
            card.child(risk_notice(s, p)).child(
                row()
                    .gap(10.)
                    .flex_wrap()
                    .child(controls::primary(
                        p,
                        "firmware-confirm",
                        tr!("firmware.install_now"),
                        s.can_flash(),
                        State::start_flash,
                    ))
                    .child(controls::outline(
                        p,
                        "firmware-cancel",
                        tr!("picker.cancel"),
                        true,
                        State::cancel_flash,
                    )),
            )
        }
        Flash::Key => card.child(
            text(tr!(
                "firmware.confirm_in_time",
                instructions = instructions.unwrap_or(tr!("firmware.confirm"))
            ))
            .key("flash-key")
            .font(theme::BIG)
            .color(p.text)
            .wrap()
            .w_full(),
        ),
        Flash::Entering => card.child(note(tr!(
            "firmware.connecting_to_your_neuron_keep_usb_connected"
        ))),
        Flash::Port { error, .. } => {
            if let Some(why) = error {
                card = card.child(surface::alert(p, tr!("firmware.couldn_t_connect"), why));
            }
            let card = card.child(note(tr!("firmware.select_your_neuron_in_the_browser_to")));
            #[cfg(target_arch = "wasm32")]
            let card = card.child(row().child(controls::primary(
                p,
                "flash-port",
                tr!("install.connect_neuron"),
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
            .child(note(tr!(
                "firmware.keep_usb_connected_until_the_update_finishes"
            )))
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
            .child(note(tr!(
                "firmware.keep_both_halves_cabled_until_the_update"
            )))
        }
        Flash::Restarting => card.child(note(tr!(
            "firmware.your_keyboard_is_restarting_keep_usb_connected"
        ))),
    }
}

fn status(p: &Palette, status: &FirmwareStatus) -> Option<El> {
    let (message, ink) = match status {
        FirmwareStatus::Unavailable => return None,
        FirmwareStatus::Checking => (tr!("firmware.checking_for_updates").into(), p.muted),
        FirmwareStatus::Current => (tr!("firmware.up_to_date").into(), p.good),
        FirmwareStatus::Update(version) => (
            tr!("firmware.update_available_version", version = version),
            p.accent_soft,
        ),
        FirmwareStatus::Newer(version) => (
            tr!(
                "firmware.installed_version_is_newer_than_version",
                version = version
            ),
            p.soft,
        ),
        FirmwareStatus::Unknown(version) => (
            tr!("firmware.available_version_version", version = version),
            p.soft,
        ),
        FirmwareStatus::Failed => {
            return Some(
                row()
                    .items_center()
                    .gap(8.)
                    .flex_wrap()
                    .child(
                        surface::note(p, tr!("firmware.could_not_check_for_updates")).color(p.warn),
                    )
                    .child(controls::outline(
                        p,
                        "retry-update",
                        tr!("firmware.retry"),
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
        Some(Link::Radio) => tr!("firmware.unavailable_over_rf"),
        Some(Link::Bluetooth) => tr!("firmware.unavailable_over_bluetooth"),
        Some(Link::Cable) => tr!("firmware.version_not_reported"),
        None if side.is_some_and(|s| !s.connected) => tr!("battery.disconnected"),
        None => tr!("firmware.unavailable"),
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
        text(tr!(
            "firmware.left_left_right_right",
            left = left,
            right = right
        ))
        .key("scanner-versions")
        .font(theme::STRONG)
        .color(p.text)
        .wrap()
        .w_full(),
    );
    let Some(release) = kb.scanner_release.as_ref() else {
        return Some(surface::card(p, tr!("firmware.keyboard_halves"), body));
    };
    let state = kb.halves_status()?;
    let (message, ink) = match state {
        HalvesStatus::Older => {
            let label = match versions.each_ref().map(|v| {
                v.as_ref()
                    .is_some_and(|v| v.cmp_precedence(release).is_eq())
            }) {
                [true, false] => tr!("firmware.right_half_update_available"),
                [false, true] => tr!("firmware.left_half_update_available"),
                _ => tr!("firmware.update_available"),
            };
            (format!("{label} · {release}"), p.accent_soft)
        }
        HalvesStatus::Current => (tr!("firmware.both_halves_up_to_date").into(), p.good),
        HalvesStatus::Newer => (
            tr!(
                "firmware.a_half_is_newer_than_release_both",
                release = release
            ),
            p.soft,
        ),
        HalvesStatus::Unknown => (
            tr!("firmware.latest_version_release", release = release),
            p.soft,
        ),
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
            tr!("firmware.older_firmware_may_not_report_a_version")
        } else {
            tr!("firmware.connect_both_halves_to_the_neuron_by")
        };
        body = body.child(surface::note(p, hint));
    }
    Some(surface::card(p, tr!("firmware.keyboard_halves"), body))
}

pub fn view(s: &State, p: &Palette) -> El {
    let running = s.ready().map(|kb| {
        let install = matches!(s.flash, Flash::Idle | Flash::Failed(_)).then(|| {
            controls::outline(
                p,
                "install-firmware",
                tr!("firmware.install_another"),
                true,
                State::show_installer,
            )
        });
        surface::card(
            p,
            if s.focus_target().is_some() {
                tr!("firmware.installed_neuron_firmware")
            } else {
                tr!("firmware.installed_firmware")
            },
            row()
                .w_full()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(10.)
                .child(
                    col()
                        .gap(6.)
                        .child(
                            text(tr!("firmware.version_version", version = kb.device.version))
                                .key("firmware-version")
                                .font(theme::BIG)
                                .color(p.text),
                        )
                        .children(status(p, &kb.firmware_status)),
                )
                .children(install),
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
            .child(surface::card(p, tr!("firmware.update"), update(s, p))),
    )
}

mod install;
pub use install::{dismiss_install, first_install, install_navigation};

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
