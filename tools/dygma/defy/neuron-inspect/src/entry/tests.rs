use super::{Mock, Result};
use crate::{
    entry::{enter, parse},
    enumeration::Profile::{Embassy, Stock},
};
use std::{ffi::OsString, fs, path::Path};

const PRODUCT: &[u8] = b"Defy-wireless \r\n.\r\n";
const STOCK: &[u8] = b"v2.6.0\r\n.\r\n";
const FIRMWARE: &[u8] = b"v2.2.1 \r\n.\r\n";
const OTHER: &[u8] = b"v0.1.0-rust-prototype\r\n.\r\n";
const EMPTY: &[u8] = b"\r\n.\r\n";
const YES: &[u8] = b"true \r\n.\r\n";
const NO: &[u8] = b"false \r\n.\r\n";

fn mock(replies: &[&'static [u8]]) -> Mock {
    Mock {
        fragments: replies.iter().copied().collect(),
        ..Mock::default()
    }
}

fn exchange(replies: &[&'static [u8]], seen: bool) -> (Result<()>, Vec<u8>) {
    let mut port = mock(replies);
    let result = enter(&mut port, Stock, || seen);
    (result, port.sent)
}

pub(super) fn capture(dir: &Path) -> Result<()> {
    for (name, replies) in [
        ("stock-key", &[PRODUCT, STOCK, FIRMWARE, EMPTY, NO, YES][..]),
        ("stock-auto", &[PRODUCT, STOCK, FIRMWARE, EMPTY, YES][..]),
    ] {
        let (result, sent) = exchange(replies, true);
        result?;
        fs::write(dir.join(format!("{name}.entry")), sent)?;
    }
    Ok(())
}

#[test]
fn stock_requires_its_own_confirmation() {
    let args = |s: &str| s.split_whitespace().map(OsString::from).collect::<Vec<_>>();
    let mode = "--enter-bootloader stock";
    assert_eq!(parse(&args(mode)).unwrap(), (Stock, None));
    let live = format!("{mode} --port /dev/ttyACM7");
    assert_eq!(
        parse(&args(&format!("{live} --confirm-settings-erase"))).unwrap(),
        (Stock, Some("/dev/ttyACM7"))
    );
    assert_eq!(
        parse(&args(
            "--enter-bootloader persistence --port /dev/ttyACM7 --confirm-request-page"
        ))
        .unwrap(),
        (Embassy, Some("/dev/ttyACM7"))
    );
    for bad in [
        live.clone(),
        format!("{live} --confirm-request-page"),
        format!("{live} --confirm-settings-erase --write"),
        format!("--identify-crc {live} --confirm-settings-erase"),
        format!("{mode} --port --write --confirm-settings-erase"),
        "--enter-bootloader rust".into(),
        "--enter-bootloader persistence --port /dev/ttyACM7 --confirm-settings-erase".into(),
        "--enter-bootloader rust-key".into(),
    ] {
        assert!(parse(&args(&bad)).is_err(), "{bad}");
    }
}

#[test]
fn exact_commands_and_no_retry_on_missing_enumeration() {
    let expected = b"hardware.version\nversion\nhardware.firmware\nupgrade.start\n\
                     upgrade.isReady\nupgrade.isReady\nupgrade.neuron\n";
    for seen in [false, true] {
        let (result, sent) = exchange(&[PRODUCT, STOCK, FIRMWARE, EMPTY, NO, YES], seen);
        assert_eq!(result.is_ok(), seen);
        assert_eq!(sent, expected);
    }
}

#[test]
fn invalid_preconditions_stop_before_reset() {
    for replies in [
        &[EMPTY][..],
        &[PRODUCT, OTHER],
        &[PRODUCT, STOCK, EMPTY],
        &[PRODUCT, STOCK, FIRMWARE, b"error\r\n.\r\n"],
        &[PRODUCT, STOCK, FIRMWARE, EMPTY, b"1 \r\n.\r\n"],
        &[PRODUCT, STOCK, FIRMWARE, EMPTY, &[b'a'; 64]],
    ] {
        let mut port = mock(replies);
        assert!(enter(&mut port, Stock, || panic!("no reset expected")).is_err());
        assert!(!port.sent.ends_with(b"upgrade.neuron\n"));
    }
    let mut port = mock(&[PRODUCT, STOCK, FIRMWARE, EMPTY]);
    port.fragments.extend([NO; 100]);
    assert!(enter(&mut port, Stock, || panic!()).is_err());
    assert_eq!(port.reads.len(), 104);
    let mut port = mock(&[PRODUCT, STOCK, FIRMWARE, EMPTY, YES]);
    port.pending_after = Some(5);
    assert!(enter(&mut port, Stock, || panic!()).is_err());
    assert!(!port.sent.ends_with(b"upgrade.neuron\n"));
}

const KEY: &[u8] = b"key-required \r\n.\r\n";
const WAIT: &[u8] = b"waiting \r\n.\r\n";
const PRESSED: &[u8] = b"confirmed \r\n.\r\n";

#[test]
fn persistence_entry_needs_a_fresh_key_and_never_retries() {
    let mut port = mock(&[PRODUCT, OTHER, KEY, WAIT, WAIT, PRESSED, EMPTY]);
    enter(&mut port, Embassy, || true).unwrap();
    assert_eq!(
        port.sent,
        b"hardware.version\nversion\nbootloader.reboot\nbootloader.reboot arm\n\
          bootloader.reboot\nbootloader.reboot\nbootloader.reboot confirm\n"
    );
    for replies in [
        &[PRODUCT, STOCK][..],
        &[PRODUCT, OTHER, b"ready \r\n.\r\n"],
        &[PRODUCT, OTHER, KEY, PRESSED],
        &[PRODUCT, OTHER, KEY, WAIT, KEY],
        &[PRODUCT, OTHER, KEY, WAIT, EMPTY],
    ] {
        let mut port = mock(replies);
        assert!(enter(&mut port, Embassy, || panic!()).is_err());
        assert!(!port.sent.ends_with(b"confirm\n"));
    }
    let mut port = mock(&[PRODUCT, OTHER, KEY, WAIT]);
    port.fragments.extend([WAIT; 100]);
    assert!(enter(&mut port, Embassy, || panic!()).is_err());
    assert_eq!(port.reads.len(), 104);
    for last in [&b""[..], b"unavailable \r\n.\r\n"] {
        let mut port = mock(&[PRODUCT, OTHER, KEY, WAIT, PRESSED, last]);
        assert!(enter(&mut port, Embassy, || true).is_err());
        assert!(port.sent.ends_with(b"bootloader.reboot confirm\n"));
    }
}
