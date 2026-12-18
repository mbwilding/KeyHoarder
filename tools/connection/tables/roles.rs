use super::*;
use defy_core::focus::{Focus, image};

const MANAGER: usize = 0x200113ba;
const FIRST: u16 = 53980;

fn feed(focus: &mut Focus, bytes: &[u8]) {
    for &byte in bytes {
        assert!(focus.push(byte).is_none());
    }
}

fn configure(pages: &mut [u8; image::SIZE], seed: usize) {
    let count: extern "C" fn(usize) = unsafe { core::mem::transmute(0x46f8fusize) };
    let rebuild: extern "C" fn(usize) = unsafe { core::mem::transmute(0x46fefusize) };
    unsafe {
        core::ptr::write_bytes(MANAGER as *mut u8, 0, 2392);
    }
    let taps = [4, 0x104, 0x804, 0x84, 224, 0x44, 0x4454, 1];
    for i in 0..128 {
        let tap = taps[(seed / 4 + i / 8) % taps.len()];
        let hold = match seed % 4 {
            0 => 224 + i as u16 % 8,
            1 => 0x1e0 + i as u16 % 8,
            2 => 0x442a + i as u16 % 10,
            _ => 0x4454 + i as u16 % 10,
        };
        for (j, value) in [tap, hold, 1, 1, 1, 1].into_iter().enumerate() {
            let offset = 12 * i + 2 * j;
            for (k, byte) in value.to_le_bytes().into_iter().enumerate() {
                put(MANAGER + offset + k, byte);
                pages[84 + offset + k] = byte;
            }
        }
    }
    count(MANAGER);
    rebuild(MANAGER);
}

fn compare_map(seed: usize) {
    let mut pages = [0xff; image::SIZE];
    image::save(&mut Focus::default(), &mut pages).unwrap();
    configure(&mut pages, seed);
    let mut rust = image::restore(&pages).unwrap();
    feed(&mut rust, b"keymap.custom");
    for i in 0..KEYS {
        let value = match i {
            0..128 => FIRST + i as u16,
            128..384 => 0xc011 + (i - 128) as u16,
            384..640 => 0xc811 + (i - 384) as u16,
            _ => [0, 65535, 0xc095, 0xc015, 0xd012, 0xd013, 0x104, 4][i % 8],
        };
        put(INPUT + 2 * i, (value >> 8) as u8);
        put(INPUT + 2 * i + 1, value as u8);
        feed(&mut rust, b" ");
        let mut divisor = 10000;
        while divisor > 1 && value < divisor {
            divisor /= 10;
        }
        while divisor > 0 {
            feed(&mut rust, &[b'0' + (value / divisor % 10) as u8]);
            divisor /= 10;
        }
    }
    assert_eq!(rust.push(b'\n'), Some(&b"\r\n.\r\n"[..]));
    image::save(&mut rust, &mut pages).unwrap();
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x48025usize) };
    put(COMMIT, 0);
    word(LENGTH, KEYS as u32);
    word(INDEX, 0);
    word(OUTPUT, 0);
    focus(0, c"keymap.custom".as_ptr().cast());
    assert_eq!(get(COMMIT), 1);
    for i in 0..2 * KEYS {
        if get(IMAGE + KEYMAP + i) != pages[KEYMAP + i] {
            fail(b"role storage\0");
        }
    }
    feed(&mut rust, b"keymap.custom");
    let reply = rust
        .push(b'\n')
        .unwrap()
        .strip_suffix(b"\r\n.\r\n")
        .unwrap();
    let mut values = reply.split(|&b| b == b' ');
    for i in 0..KEYS {
        let value = core::str::from_utf8(values.next().unwrap())
            .unwrap()
            .parse::<u16>()
            .unwrap();
        put(EXPECTED + 2 * i, (value >> 8) as u8);
        put(EXPECTED + 2 * i + 1, value as u8);
    }
    assert_eq!(values.next(), Some(&b""[..]));
    assert!(values.next().is_none());
    focus(0, c"keymap.custom".as_ptr().cast());
    assert_eq!(read(OUTPUT), KEYS);
}

pub(super) fn exercise() {
    for seed in 0..32 {
        compare_map(seed);
    }
    print(b"keymaps matched 32 role tables\n\0");
}
