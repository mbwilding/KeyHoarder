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
            tables(pages);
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
        let store = transfer(pages, name, digits, split, start, delay);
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

fn transfer(
    pages: &[u8; image::SIZE],
    name: &str,
    digits: &str,
    split: usize,
    start: u32,
    delay: u32,
) -> image::eeprom::Eeprom {
    word(CLOCK, start);
    word(DELAY, delay);
    let mut rust = image::restore(pages).unwrap();
    let mut store = image::eeprom::Eeprom::begin(*pages);
    for (i, &b) in pages.iter().enumerate() {
        put(IMAGE + i, b);
    }
    if matches!(name, "macros.map" | "keymap.custom") {
        put(header::VALID, 0);
    } else {
        crate::timings::initialise_serial(pages);
    }
    let prefix = name.len() + 1 + split;
    let next = c"settings.crc";
    let end = name.len() + digits.len() + 2;
    let line = name
        .bytes()
        .chain([b' '])
        .chain(digits.bytes())
        .chain([b'\n'])
        .chain(next.to_bytes().iter().copied())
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
    word(END, (end + next.to_bytes().len() + 1) as u32);
    put(COMMIT, 0);
    cycle();
    assert_eq!(read(INDEX), end);
    assert_eq!(millis(), start.wrapping_add(delay));
    assert_eq!(
        get(COMMIT),
        if name == "qukeys.minimumHoldTime" {
            2
        } else {
            1
        }
    );
    assert_eq!(read(OUTPUT), 5);
    for (i, &b) in b"\r\n.\r\n".iter().enumerate() {
        assert_eq!(get(TX + i), b);
    }
    feed(&mut rust, &digits.as_bytes()[split..]);
    ack(&mut rust);
    assert!(store.capture(&mut rust, millis()).unwrap());
    let commits = get(COMMIT);
    feed(&mut rust, next.to_bytes());
    frame(&mut rust, next, read(END));
    assert_eq!(get(COMMIT), commits);
    store
}

fn tables(pages: &[u8; image::SIZE]) {
    let mut aligned = 0;
    let mut shifted = 0;
    let mut buffer = [0; 320];
    let mut count = 0;
    let mut changed = 0;
    let mut seeded = *pages;
    seeded[START..START + 5].fill(11);
    seeded[KEYMAP + 8..KEYMAP + 10].copy_from_slice(&7u16.to_be_bytes());
    let pages = &seeded;
    for (name, digits) in [("macros.map", "8 123 0 0"), ("keymap.custom", "4 260 5 6")] {
        for start in [0, u32::MAX - 500] {
            for delay in [0, TIMEOUT - 1, TIMEOUT, TIMEOUT + 1] {
                for packets in 1..=4 {
                    for n in 0..=3 {
                        let (input, split) = fixture::aligned(name, packets, n, &mut buffer);
                        shifted +=
                            usize::from(table(pages, name, input, split, start, delay, false));
                        aligned += 1;
                    }
                }
                for split in 0..=digits.len() {
                    changed += usize::from(table(pages, name, digits, split, start, delay, true));
                    count += 1;
                }
            }
        }
    }
    assert_eq!(aligned, 256);
    assert_eq!(shifted, 96);
    print(b"seal matched 256 packet boundary stalls with 96 stock shifts\n\0");
    assert_eq!(count, 160);
    assert_eq!(changed, 48);
    print(b"seal matched 48 incomplete short retries and 48 full repairs\n\0");
    print(b"seal matched 160 table stalls with 48 stock shifts\n\0");
}

fn append(image: &mut [u8], pos: &mut usize, at: usize, value: u16) {
    if at == START {
        image[*pos] = value as u8;
        *pos += 1;
    } else {
        image[*pos..*pos + 2].copy_from_slice(&value.to_be_bytes());
        *pos += 2;
    }
}

#[inline(never)]
fn retry(at: usize, digits: &str, shifted: &[u8; image::SIZE], full: &[u8; image::SIZE]) {
    let (name, len, width) = if at == START {
        (c"macros.map", SIZE, 1)
    } else {
        (c"keymap.custom", KEYS, 2)
    };
    let mut rust = image::restore(shifted).unwrap();
    let mut store = image::eeprom::Eeprom::begin(*shifted);
    let mut short = *full;
    let fifth = at + 4 * width..at + 5 * width;
    short[fifth.clone()].copy_from_slice(&shifted[fifth]);
    assert_ne!(short, *full);
    let mut args = [0; CAPACITY];
    let mut used = 0;
    for bytes in full[at..at + len * width].chunks_exact(width) {
        if used != 0 {
            args[used] = b' ';
            used += 1;
        }
        let value = if width == 1 {
            u16::from(bytes[0])
        } else {
            u16::from_be_bytes([bytes[0], bytes[1]])
        };
        used += decimal(&mut args[used..], value);
    }
    for (input, expected) in [(digits.as_bytes(), &short), (&args[..used], full)] {
        put(COMMIT, 0);
        compare(&mut rust, name, input);
        assert!(store.capture(&mut rust, millis()).unwrap());
        assert_eq!(store.buffer(), expected);
        for (i, &b) in expected.iter().enumerate() {
            assert_eq!(get(IMAGE + i), b);
        }
        compare(&mut rust, name, b"");
        assert_eq!(get(COMMIT), 1);
    }
}

fn table(
    pages: &[u8; image::SIZE],
    name: &str,
    digits: &str,
    split: usize,
    start: u32,
    delay: u32,
    retry_short: bool,
) -> bool {
    let at = if name == "macros.map" { START } else { KEYMAP };
    let store = transfer(pages, name, digits, split, start, delay);
    let insert = delay >= TIMEOUT && digits.as_bytes().get(split).is_some_and(u8::is_ascii_digit);
    let mut full = *pages;
    let mut expected = *pages;
    let (before, after) = digits.split_at(split);
    let mut pos = at;
    for token in digits.split(' ') {
        append(&mut full, &mut pos, at, token.parse().unwrap());
    }
    if insert {
        pos = at;
        for token in before.split(' ').chain(after.split(' ')) {
            append(&mut expected, &mut pos, at, token.parse().unwrap_or(0));
        }
    } else {
        expected = full;
    }
    assert_eq!(store.buffer(), &full);
    for (i, &b) in expected.iter().enumerate() {
        assert_eq!(get(IMAGE + i), b);
    }

    if retry_short && expected != full {
        retry(at, digits, &expected, &full);
    }
    expected != full
}
