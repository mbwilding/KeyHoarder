use super::*;

const CLOCK: usize = METHODS + 84;
const DELAY: usize = CLOCK + 4;
const END: usize = DELAY + 4;
const TIMEOUT: u32 = 1000;

extern "C" fn millis() -> u32 {
    read(CLOCK) as u32
}

extern "C" fn deliver() {
    assert!(read(LENGTH) < read(END));
    word(LENGTH, read(END) as u32);
    word(CLOCK, millis().wrapping_add(read(DELAY) as u32));
}

pub(super) fn exercise(pages: &[u8; image::SIZE]) {
    let timeout = read(STREAM + 8);
    word(STREAM + 8, TIMEOUT);
    crate::with_hooks(
        [
            (0x2e718, millis as *const ()),
            (0x3ecf4, deliver as *const ()),
        ],
        || {
            let mut count = 0;
            let mut changed = 0;
            for (name, digits, offset, width) in [
                ("mouse.speed", "253", 1649, 1),
                ("qukeys.minimumHoldTime", "149", 4458, 1),
                ("superkeys.timeout", "54321", 4472, 2),
                ("superkeys.holdstart", "21234", 4468, 2),
                ("mouse.speedDelay", "253 149", 1650, 2),
                ("mouse.accelDelay", "253 149", 1653, 2),
                ("mouse.wheelDelay", "253 149", 1656, 2),
                ("qukeys.holdTimeout", "253 149", 4455, 2),
            ] {
                for start in [0, u32::MAX - 500] {
                    for delay in [0, TIMEOUT - 1, TIMEOUT, TIMEOUT + 1] {
                        for split in 0..=digits.len() {
                            let case = Case {
                                name,
                                digits,
                                offset,
                                width,
                                split,
                            };
                            changed += usize::from(case.run(pages, start, delay));
                            count += 1;
                        }
                    }
                }
            }
            assert_eq!(count, 416);
            assert_eq!(changed, 144);
        },
    );
    word(STREAM + 8, timeout as u32);
    print(b"seal matched 416 decimal input stalls with 144 stock divergences\n\0");
}

struct Case<'a> {
    name: &'a str,
    digits: &'a str,
    offset: usize,
    width: usize,
    split: usize,
}

impl Case<'_> {
    fn run(self, pages: &[u8; image::SIZE], start: u32, delay: u32) -> bool {
        let Self {
            name,
            digits,
            offset,
            width,
            split,
        } = self;
        word(CLOCK, start);
        word(DELAY, delay);
        let mut rust = image::restore(pages).unwrap();
        let mut store = image::eeprom::Eeprom::begin(*pages);
        for (i, &b) in pages.iter().enumerate() {
            put(IMAGE + i, b);
        }
        crate::timings::initialise_serial(pages);
        let prefix = name.len() + 1 + split;
        let line = name
            .bytes()
            .chain([b' '])
            .chain(digits.bytes())
            .chain([b'\n']);
        for (i, b) in line.enumerate() {
            put(RX + i, b);
            if i < prefix {
                feed(&mut rust, &[b]);
            }
        }
        assert!(!store.capture(&mut rust, start).unwrap());
        word(INDEX, 0);
        word(OUTPUT, 0);
        word(LENGTH, prefix as u32);
        word(END, (name.len() + digits.len() + 2) as u32);
        put(COMMIT, 0);
        cycle();
        assert_eq!(read(INDEX), read(END));
        assert_eq!(millis(), start.wrapping_add(delay));
        assert_eq!(get(COMMIT), if offset == 4458 { 2 } else { 1 });
        assert_eq!(read(OUTPUT), 5);
        for (i, &b) in b"\r\n.\r\n".iter().enumerate() {
            assert_eq!(get(TX + i), b);
        }
        feed(&mut rust, &digits.as_bytes()[split..]);
        ack(&mut rust);
        assert!(store.capture(&mut rust, millis()).unwrap());
        let (all, partial) = if let Some((low, high)) = digits.split_once(' ') {
            let all = [low.parse().unwrap(), high.parse().unwrap()];
            let mut partial = all;
            if split < low.len() {
                partial[0] = low[..split].parse().unwrap_or(0);
            } else if split > low.len() + 1 && split < digits.len() {
                partial[1] = digits[split..].parse().unwrap();
            }
            (all, partial)
        } else {
            (
                digits.parse::<u16>().unwrap().to_le_bytes(),
                digits[..split].parse::<u16>().unwrap_or(0).to_le_bytes(),
            )
        };
        let chosen = if delay < TIMEOUT { all } else { partial };
        let mut expected = *pages;
        expected[offset..offset + width].copy_from_slice(&chosen[..width]);
        if offset == 4458 {
            expected[4471] = chosen[0];
        }
        for (i, &b) in expected.iter().enumerate() {
            assert_eq!(get(IMAGE + i), b);
        }
        expected[offset..offset + width].copy_from_slice(&all[..width]);
        if offset == 4458 {
            expected[4471] = all[0];
        }
        assert_eq!(store.buffer(), &expected);
        chosen != all
    }
}
