use super::{Mock, Result};
use crate::{
    entry::{enter, parse},
    enumeration::Profile::{self, Embassy, Stock},
};
use std::{ffi::OsString, fs, path::Path};

const PRODUCT: &[u8] = b"Defy-wireless \r\n.\r\n";
const STOCK: &[u8] = b"v2.6.0\r\n.\r\n";
const FIRMWARE: &[u8] = b"v2.2.1 \r\n.\r\n";
const RUST: &[u8] = concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype\r\n.\r\n").as_bytes();
const EMPTY: &[u8] = b"\r\n.\r\n";
const READY: &[u8] = b"ready \r\n.\r\n";
const YES: &[u8] = b"true \r\n.\r\n";
const NO: &[u8] = b"false \r\n.\r\n";

fn mock(replies: &[&'static [u8]]) -> Mock {
    Mock {
        fragments: replies.iter().copied().collect(),
        ..Mock::default()
    }
}

fn exchange(profile: Profile, replies: &[&'static [u8]], seen: bool) -> (Result<()>, Vec<u8>) {
    let mut port = mock(replies);
    let result = enter(&mut port, profile, false, || seen);
    (result, port.sent)
}

pub(super) fn capture(dir: &Path) -> Result<()> {
    fs::write(dir.join("rust-version.reply"), RUST)?;
    for (name, profile, replies) in [
        (
            "stock-key",
            Stock,
            &[PRODUCT, STOCK, FIRMWARE, EMPTY, NO, YES][..],
        ),
        (
            "stock-auto",
            Stock,
            &[PRODUCT, STOCK, FIRMWARE, EMPTY, YES][..],
        ),
        ("rust", Embassy, &[PRODUCT, RUST, READY, EMPTY][..]),
    ] {
        let (result, sent) = exchange(profile, replies, true);
        result?;
        fs::write(dir.join(format!("{name}.entry")), sent)?;
    }
    Ok(())
}

#[test]
fn separate_confirmations_and_no_mixed_modes() {
    let args = |s: &str| s.split_whitespace().map(OsString::from).collect::<Vec<_>>();
    for (name, ack, other, profile) in [
        (
            "rust-key",
            "--confirm-request-page",
            "--confirm-settings-erase",
            Embassy,
        ),
        (
            "stock",
            "--confirm-settings-erase",
            "--confirm-request-page",
            Stock,
        ),
        (
            "rust",
            "--confirm-request-page",
            "--confirm-settings-erase",
            Embassy,
        ),
    ] {
        let mode = format!("--enter-bootloader {name}");
        assert_eq!(parse(&args(&mode)).unwrap(), (profile, None));
        let live = format!("{mode} --port /dev/ttyACM7");
        assert_eq!(
            parse(&args(&format!("{live} {ack}"))).unwrap(),
            (profile, Some("/dev/ttyACM7"))
        );
        for bad in [
            live.clone(),
            format!("{live} {other}"),
            format!("{live} {ack} --write"),
            format!("--identify-crc {live} {ack}"),
            format!("{mode} --port --write {ack}"),
        ] {
            assert!(parse(&args(&bad)).is_err());
        }
    }
}

#[test]
fn exact_commands_and_no_retry_on_missing_enumeration() {
    let stock = b"hardware.version\nversion\nhardware.firmware\nupgrade.start\n\
                  upgrade.isReady\nupgrade.isReady\nupgrade.neuron\n";
    let rust = b"hardware.version\nversion\nbootloader.reboot\nbootloader.reboot confirm\n";
    for (profile, replies, expected) in [
        (
            Stock,
            &[PRODUCT, STOCK, FIRMWARE, EMPTY, NO, YES][..],
            &stock[..],
        ),
        (
            Embassy,
            &[PRODUCT, RUST, b"rea", b"dy \r\n.", b"\r\n", EMPTY][..],
            &rust[..],
        ),
    ] {
        for seen in [false, true] {
            let (result, sent) = exchange(profile, replies, seen);
            assert_eq!(result.is_ok(), seen);
            assert_eq!(sent, expected);
        }
    }
}

#[test]
fn invalid_preconditions_stop_before_reset() {
    for (profile, replies) in [
        (Stock, &[EMPTY][..]),
        (Stock, &[PRODUCT, RUST]),
        (Stock, &[PRODUCT, STOCK, EMPTY]),
        (Stock, &[PRODUCT, STOCK, FIRMWARE, b"error\r\n.\r\n"]),
        (Stock, &[PRODUCT, STOCK, FIRMWARE, EMPTY, b"1 \r\n.\r\n"]),
        (Embassy, &[PRODUCT, STOCK]),
        (Embassy, &[PRODUCT, RUST, b"unavailable \r\n.\r\n"]),
        (Embassy, &[PRODUCT, RUST, b"ready \r\n.\r\nextra\r\n.\r\n"]),
        (Embassy, &[PRODUCT, RUST, b"ready", b""]),
        (Embassy, &[PRODUCT, RUST, &[b'a'; 64]]),
    ] {
        let mut port = mock(replies);
        assert!(enter(&mut port, profile, false, || panic!("no reset expected")).is_err());
        assert!(!port.sent.ends_with(b"confirm\n") && !port.sent.ends_with(b"upgrade.neuron\n"));
    }
    let mut port = mock(&[PRODUCT, STOCK, FIRMWARE, EMPTY]);
    port.fragments.extend([NO; 100]);
    assert!(enter(&mut port, Stock, false, || panic!()).is_err());
    assert_eq!(port.reads.len(), 104);
    let mut port = mock(&[PRODUCT, RUST, READY]);
    port.pending_after = Some(3);
    assert!(enter(&mut port, Embassy, false, || panic!()).is_err());
    assert!(!port.sent.ends_with(b"confirm\n"));
}

#[test]
fn lost_or_rejected_rust_reply_is_not_success_even_if_usb_returns() {
    for last in [&b""[..], b"unavailable \r\n.\r\n"] {
        let (result, sent) = exchange(Embassy, &[PRODUCT, RUST, READY, last], true);
        assert!(result.is_err());
        assert!(sent.ends_with(b"bootloader.reboot confirm\n"));
    }
}

const KEY: &[u8] = b"key-required \r\n.\r\n";
const WAIT: &[u8] = b"waiting \r\n.\r\n";
const PRESSED: &[u8] = b"confirmed \r\n.\r\n";

#[test]
fn keyed_entry_never_falls_back_or_retries() {
    let mut port = mock(&[PRODUCT, RUST, KEY, WAIT, WAIT, PRESSED, EMPTY]);
    enter(&mut port, Embassy, true, || true).unwrap();
    assert_eq!(port.sent, b"hardware.version\nversion\nbootloader.reboot\nbootloader.reboot arm\nbootloader.reboot\nbootloader.reboot\nbootloader.reboot confirm\n");
    for replies in [
        &[PRODUCT, RUST, READY][..],
        &[PRODUCT, RUST, KEY, PRESSED],
        &[PRODUCT, RUST, KEY, WAIT, KEY],
        &[PRODUCT, RUST, KEY, WAIT, READY],
        &[PRODUCT, RUST, KEY, WAIT, EMPTY],
    ] {
        let mut port = mock(replies);
        assert!(enter(&mut port, Embassy, true, || panic!()).is_err());
        assert!(!port.sent.ends_with(b"confirm\n"));
    }
    let mut port = mock(&[PRODUCT, RUST, KEY, WAIT]);
    port.fragments.extend([WAIT; 100]);
    assert!(enter(&mut port, Embassy, true, || panic!()).is_err());
    assert_eq!(port.reads.len(), 104);
}
