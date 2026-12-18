use super::*;

pub(super) fn exercise(pages: &[u8; image::SIZE]) {
    let mut rust = image::restore(pages).unwrap();
    let mut store = image::eeprom::Eeprom::begin(*pages);
    for (i, &b) in pages.iter().enumerate() {
        put(IMAGE + i, b);
    }
    crate::timings::initialise_serial(pages);
    let mut count = 0;
    let mut truncated = 0;
    for (name, split) in [
        (c"mouse.speed", false),
        (c"mouse.speedDelay", true),
        (c"mouse.accelSpeed", false),
        (c"mouse.accelDelay", true),
        (c"mouse.wheelSpeed", false),
        (c"mouse.wheelDelay", true),
        (c"mouse.speedLimit", false),
        (c"qukeys.holdTimeout", true),
        (c"qukeys.overlapThreshold", false),
        (c"qukeys.minimumHoldTime", false),
        (c"qukeys.minimumPriorInterval", false),
        (c"superkeys.repeat", false),
        (c"superkeys.timeout", false),
        (c"superkeys.overlap", false),
        (c"superkeys.holdstart", false),
        (c"superkeys.waitfor", false),
    ] {
        compare(&mut rust, name, b"");
        for v in [
            0u16, 1, 99, 100, 101, 127, 128, 254, 255, 256, 257, 511, 512, 1999, 2000, 2001, 60000,
            60001, 65534, 65535,
        ] {
            let mut digits = [0; 8];
            let used = if split && v > 255 {
                let at = match name.to_bytes() {
                    b"mouse.speedDelay" => 1650,
                    b"mouse.accelDelay" => 1653,
                    b"mouse.wheelDelay" => 1656,
                    b"qukeys.holdTimeout" => 4455,
                    _ => unreachable!(),
                };
                let full = decimal(&mut digits, v);
                put(COMMIT, 0);
                compare(&mut rust, name, &digits[..full]);
                assert_eq!(get(COMMIT), 1);
                assert!(store.capture(&mut rust, count).unwrap());
                assert_eq!(&store.buffer()[at..at + 2], &v.to_le_bytes());
                assert_eq!([get(IMAGE + at), get(IMAGE + at + 1)], [v as u8, 0]);
                let n = decimal(&mut digits, v & 255);
                let mut low = image::restore(pages).unwrap();
                feed(&mut low, name.to_bytes());
                feed(&mut low, b" ");
                feed(&mut low, &digits[..n]);
                ack(&mut low);
                compare(&mut low, name, b"");
                truncated += 1;
                digits[n] = b' ';
                n + 1 + decimal(&mut digits[n + 1..], v >> 8)
            } else {
                decimal(&mut digits, v)
            };
            put(COMMIT, 0);
            compare(&mut rust, name, &digits[..used]);
            let commits = match name.to_bytes() {
                b"qukeys.minimumHoldTime" => 2,
                b"superkeys.holdstart" if v == u16::MAX => 2,
                b"superkeys.waitfor" if v > 2000 => 0,
                _ => 1,
            };
            assert_eq!(store.capture(&mut rust, count).unwrap(), commits != 0);
            assert_eq!(get(COMMIT), commits);
            for (i, &b) in store.buffer().iter().enumerate() {
                assert_eq!(get(IMAGE + i), b);
            }
            compare(&mut rust, name, b"");
            if name == c"qukeys.minimumHoldTime" {
                compare(&mut rust, c"superkeys.overlap", b"");
            }
            count += 1;
        }
    }
    assert_eq!(count, 320);
    assert_eq!(truncated, 44);
    print(b"seal confirmed 44 single decimal truncations\n\0");
    print(b"seal matched 320 serial timing edits\n\0");
}

pub(super) fn other(pages: &[u8; image::SIZE]) {
    initialise(pages);
    crate::with_hooks(
        [0x40d28, 0x40ca8, 0x4b9ac].map(|at| (at, no as *const ())),
        || edits(pages),
    );
}

pub(super) fn initialise(pages: &[u8; image::SIZE]) {
    for (i, &b) in pages.iter().enumerate() {
        put(IMAGE + i, b);
    }
    combos::initialise(pages);
    for (at, offset) in [
        (0x20011e0e, 1633),
        (0x2000ff76, 1896),
        (0x20011e22, 1632),
        (0x2000ff78, 1895),
        (0x2000fde8, 1659),
        (0x2000ff56, 1660),
    ] {
        header::set_half(at, offset);
    }
    for (at, offset, len) in [
        (0x20011dec, 1633, 16),
        (0x2000ff7a, 1896, 5),
        (0x20011e1b, 1632, 1),
        (0x20009bbd, 1895, 1),
        (0x2000fde6, 1659, 1),
        (0x2000ff59, 1660, 1),
    ] {
        for i in 0..len {
            put(at + i, pages[offset + i]);
        }
    }
    put(0x2000ff58, 0);
    header::set_half(0x2000ff54, 0);
    word(0x20009b1c, 0);
    crate::brightness::attach_effect();
}

fn edits(pages: &[u8; image::SIZE]) {
    let mut rust = image::restore(pages).unwrap();
    let mut store = image::eeprom::Eeprom::begin(*pages);
    let mut count = 0;
    for name in [
        c"combos.window",
        c"combos.idleTime",
        c"autoshift.enabled",
        c"autoshift.timeout",
        c"capsword.enabled",
        c"capsword.timeout",
        c"capsword.continuation",
        c"idleleds.true_sleep",
        c"idleleds.true_sleep_time",
        c"idleleds.time_limit",
        c"idleleds.wireless",
        c"led.brightness",
        c"led.brightnessUG",
        c"led.brightness.wireless",
        c"led.brightnessUG.wireless",
        c"led.fade",
        c"hardware.keyscanInterval",
        c"wireless.battery.savingMode",
        c"wireless.rf.power",
        c"wireless.rf.channelHop",
    ] {
        if name == c"autoshift.enabled" {
            shift::initialise(false);
        }
        if name == c"capsword.enabled" {
            shift::initialise(true);
        }
        compare(&mut rust, name, b"");
        for v in [
            0, 1, 2, 3, 4, 5, 7, 8, 49, 50, 255, 256, 257, 500, 501, 1000, 2001, 30000, 30001,
            65535,
        ] {
            let mut digits = [0; 5];
            let len = decimal(&mut digits, v);
            put(COMMIT, 0);
            compare(&mut rust, name, &digits[..len]);
            let commit =
                name != c"wireless.rf.channelHop" && (name != c"wireless.rf.power" || v as u8 <= 2);
            assert_eq!(store.capture(&mut rust, count).unwrap(), commit);
            assert_eq!(get(COMMIT), u8::from(commit));
            for (i, &b) in store.buffer().iter().enumerate() {
                assert_eq!(get(IMAGE + i), b);
            }
            compare(&mut rust, name, b"");
            count += 1;
        }
    }
    assert_eq!(count, 400);
    print(b"seal matched 400 other serial preference edits\n\0");
}
