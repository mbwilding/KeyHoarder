use super::*;

const MOUSE: usize = 0x499c1;
const QUKEY: usize = 0x4acad;
const SUPER: usize = 0x46a99;

pub(super) fn exercise(pages: &[u8; image::SIZE]) {
    let mut rust = image::restore(pages).unwrap();
    let mut store = image::eeprom::Eeprom::begin(*pages);
    for (i, &b) in pages.iter().enumerate() {
        put(IMAGE + i, b);
    }
    crate::timings::initialise_serial(pages);
    let mut count = 0;
    let mut truncated = 0;
    for (entry, name, split) in [
        (MOUSE, c"mouse.speed", false),
        (MOUSE, c"mouse.speedDelay", true),
        (MOUSE, c"mouse.accelSpeed", false),
        (MOUSE, c"mouse.accelDelay", true),
        (MOUSE, c"mouse.wheelSpeed", false),
        (MOUSE, c"mouse.wheelDelay", true),
        (MOUSE, c"mouse.speedLimit", false),
        (QUKEY, c"qukeys.holdTimeout", true),
        (QUKEY, c"qukeys.overlapThreshold", false),
        (QUKEY, c"qukeys.minimumHoldTime", false),
        (QUKEY, c"qukeys.minimumPriorInterval", false),
        (SUPER, c"superkeys.repeat", false),
        (SUPER, c"superkeys.timeout", false),
        (SUPER, c"superkeys.overlap", false),
        (SUPER, c"superkeys.holdstart", false),
        (SUPER, c"superkeys.waitfor", false),
    ] {
        compare(&mut rust, entry, name, b"");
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
                compare(&mut rust, entry, name, &digits[..full]);
                assert_eq!(get(COMMIT), 1);
                assert!(store.capture(&mut rust, count).unwrap());
                assert_eq!(&store.buffer()[at..at + 2], &v.to_le_bytes());
                assert_eq!([get(IMAGE + at), get(IMAGE + at + 1)], [v as u8, 0]);
                let n = decimal(&mut digits, v & 255);
                let mut low = Focus::default();
                feed(&mut low, name.to_bytes());
                feed(&mut low, b" ");
                feed(&mut low, &digits[..n]);
                ack(&mut low);
                compare(&mut low, entry, name, b"");
                truncated += 1;
                digits[n] = b' ';
                n + 1 + decimal(&mut digits[n + 1..], v >> 8)
            } else {
                decimal(&mut digits, v)
            };
            put(COMMIT, 0);
            compare(&mut rust, entry, name, &digits[..used]);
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
            compare(&mut rust, entry, name, b"");
            if name == c"qukeys.minimumHoldTime" {
                compare(&mut rust, SUPER, c"superkeys.overlap", b"");
            }
            count += 1;
        }
    }
    assert_eq!(count, 320);
    assert_eq!(truncated, 44);
    print(b"seal confirmed 44 single decimal truncations\n\0");
    print(b"seal matched 320 serial timing edits\n\0");
}
