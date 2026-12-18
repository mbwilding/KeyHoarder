use super::*;

fn send<'a>(focus: &'a mut Focus, command: &[u8]) -> &'a [u8] {
    for &byte in command {
        assert!(focus.push(byte).is_none());
    }
    focus.push(b'\n').unwrap()
}

#[test]
fn reboot_requires_exact_confirmation_and_a_verified_backend() {
    let mut f = Focus::default();
    let confirm = b"bootloader.reboot confirm";
    send(&mut f, confirm);
    assert!(!f.take_bootloader_request());
    f.set_bootloader_available(true);
    for line in [
        b"upgrade.neuron".as_slice(),
        b"bootloader.reboot",
        b"bootloader.reboot confirm ",
        b"bootloader.reboot confirm\0",
        b"bootloader.reboot CONFIRM",
        b"bootloader.reboot confirm\rx",
        b"bootloader.reboot  confirm",
    ] {
        send(&mut f, line);
        assert!(!f.take_bootloader_request());
    }
    assert_eq!(send(&mut f, confirm), END);
    assert!(f.take_bootloader_request());
    assert!(!f.take_bootloader_request());
    send(&mut f, confirm);
    f.reset_line();
    assert!(!f.take_bootloader_request());
    for &b in b"bootloader.reboot " {
        f.push(b);
    }
    f.reset_line();
    send(&mut f, b"confirm");
    assert!(!f.take_bootloader_request());
}

#[test]
fn malformed_lines_and_overflow_cannot_change_settings() {
    let mut f = Focus::default();
    send(&mut f, b"mouse.speedDelay 34 1\r");
    for line in [
        b"mouse.speedDelay 9 1 2".as_slice(),
        b"mouse.speedDelay 65536",
        b"mouse.speedDelay 1\r2",
        b"mouse.speedDelay -1",
        b"mouse.speedDelay 12\0",
    ] {
        send(&mut f, line);
        assert_eq!(send(&mut f, b"mouse.speedDelay"), b"290 \r\n.\r\n");
    }
    for b in b"macros.map "
        .iter()
        .copied()
        .chain(b"1 ".iter().copied().cycle().take(2049 * 2))
    {
        f.push(b);
    }
    assert_eq!(f.push(b'\n'), Some(END));
    assert!(send(&mut f, b"macros.map").starts_with(b"0 0 "));
    send(&mut f, b"macros.map 3 4 256");
    assert!(send(&mut f, b"macros.map").starts_with(b"0 0 "));
    for _ in 0..256 {
        f.push(b'x');
    }
    assert_eq!(send(&mut f, b"version"), END);
    assert!(send(&mut f, b"version").starts_with(b"v"));
}

#[test]
fn a_session_reset_preserves_completed_edits_only() {
    let mut f = Focus::default();
    send(&mut f, b"led.setAll 1 2 3");
    for &b in b"led.at 0 4 5 6" {
        f.push(b);
    }
    f.reset_line();
    assert_eq!(send(&mut f, b"led.at 0"), b"1 2 3 \r\n.\r\n");
    send(&mut f, b"led.at 0 6 5 4");
    assert_eq!(send(&mut f, b"led.at 0"), b"6 5 4 \r\n.\r\n");
    assert_eq!(send(&mut f, b"led.at 177"), b"1 2 3 \r\n.\r\n");
    assert_eq!(send(&mut f, b"led.at 178"), END);
}
