//! Facts about the Defy Wireless Neuron and its stock 2.6.0 firmware.

pub mod memory;
pub mod n2;
pub mod trial;
pub mod usb;
pub mod wired;

/// Help text of the stock 2.6.0 Neuron, in its original grouping.
pub const FOCUS_HELP: &str = include_str!("../../../../fixtures/defy-usb/focus-help.txt");

pub fn supports_install(board: &keyboards::Keyboard, firmware: &keyboards::Firmware) -> bool {
    let Some(profile) = firmware.first_install else {
        return false;
    };
    board.vendor == "dygma"
        && board.model == "defy"
        && (board.usb_vendor, board.usb_product) == (usb::VENDOR, usb::APPLICATION)
        && firmware.board == "neuron-wireless"
        && firmware.controller == keyboards::Controller::NeuronWireless
        && firmware.artifact == "dygma-defy-neuron-wireless"
        && profile.driver == keyboards::InstallDriver::FocusN2
        && profile.loader_usb == [usb::VENDOR, usb::LOADER]
        && profile.hardware == "Defy-wireless"
        && firmware.artifacts().nth(1) == Some("dygma-defy-neuron-wireless-keyscanner")
}

#[test]
fn refuse_a_mismatched_build_or_loader() {
    let board = &keyboards::DYGMA_DEFY;
    let mut firmware = board.firmware[0];
    assert!(supports_install(board, &firmware));
    firmware.controller = keyboards::Controller::NeuronWired;
    assert!(!supports_install(board, &firmware));
    firmware = board.firmware[0];
    firmware.first_install.as_mut().unwrap().loader_usb[1] += 1;
    assert!(!supports_install(board, &firmware));
}
