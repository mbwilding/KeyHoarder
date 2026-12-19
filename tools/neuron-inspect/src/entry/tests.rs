use super::{Mock, Result};
use crate::entry::{enter, parse};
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
    let result = enter(&mut port, || seen);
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
    assert_eq!(parse(&args(mode)).unwrap(), None);
    let live = format!("{mode} --port /dev/ttyACM7");
    assert_eq!(
        parse(&args(&format!("{live} --confirm-settings-erase"))).unwrap(),
        Some("/dev/ttyACM7")
    );
    for bad in [
        live.clone(),
        format!("{live} --confirm-request-page"),
        format!("{live} --confirm-settings-erase --write"),
        format!("--identify-crc {live} --confirm-settings-erase"),
        format!("{mode} --port --write --confirm-settings-erase"),
        "--enter-bootloader rust".into(),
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
        assert!(enter(&mut port, || panic!("no reset expected")).is_err());
        assert!(!port.sent.ends_with(b"upgrade.neuron\n"));
    }
    let mut port = mock(&[PRODUCT, STOCK, FIRMWARE, EMPTY]);
    port.fragments.extend([NO; 100]);
    assert!(enter(&mut port, || panic!()).is_err());
    assert_eq!(port.reads.len(), 104);
    let mut port = mock(&[PRODUCT, STOCK, FIRMWARE, EMPTY, YES]);
    port.pending_after = Some(5);
    assert!(enter(&mut port, || panic!()).is_err());
    assert!(!port.sent.ends_with(b"upgrade.neuron\n"));
}
