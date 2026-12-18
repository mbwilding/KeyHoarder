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

fn arg(rust: &mut Focus, i: usize, value: u16) {
    put(INPUT + 2 * i, (value >> 8) as u8);
    put(INPUT + 2 * i + 1, value as u8);
    feed(rust, b" ");
    let mut divisor = 10000;
    while divisor > 1 && value < divisor {
        divisor /= 10;
    }
    while divisor > 0 {
        feed(rust, &[b'0' + (value / divisor % 10) as u8]);
        divisor /= 10;
    }
}

fn expect(rust: &mut Focus, len: usize) {
    let reply = rust
        .push(b'\n')
        .unwrap()
        .strip_suffix(b"\r\n.\r\n")
        .unwrap();
    let mut values = reply.split(|&b| b == b' ');
    for i in 0..len {
        let value = core::str::from_utf8(values.next().unwrap())
            .unwrap()
            .parse::<u16>()
            .unwrap();
        put(EXPECTED + 2 * i, (value >> 8) as u8);
        put(EXPECTED + 2 * i + 1, value as u8);
    }
    assert_eq!(values.next(), Some(&b""[..]));
    assert!(values.next().is_none());

    word(OUTPUT, 0);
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
        arg(&mut rust, i, value);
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
    expect(&mut rust, KEYS);
    focus(0, c"keymap.custom".as_ptr().cast());
    assert_eq!(read(OUTPUT), KEYS);
    for len in [774, 420, 60, 7, 1] {
        replace(&mut rust, &mut pages, len);
    }
    feed(&mut rust, b"keymap.custom");
    for i in 0..70 {
        arg(&mut rust, i, 0xc095 + i as u16);
    }
    assert_eq!(rust.push(b'\n'), Some(&b"\r\n.\r\n"[..]));
    image::save(&mut rust, &mut pages).unwrap();
    word(LENGTH, 70);
    word(INDEX, 0);
    focus(0, c"keymap.custom".as_ptr().cast());
    assert_eq!(get(COMMIT), 1);
    feed(&mut rust, b"keymap.custom");
    expect(&mut rust, KEYS);
    focus(0, c"keymap.custom".as_ptr().cast());
    assert_eq!(read(OUTPUT), KEYS);
    for i in 0..70 {
        let numeric = 0xc095 + i as u32;
        assert_eq!(field::<2>(IMAGE + KEYMAP, i), numeric);
        assert_eq!(
            field::<2>(EXPECTED, i),
            if i < 10 {
                numeric
            } else {
                u32::from(FIRST) + i as u32
            }
        );
    }
    cold(&pages);
    for i in 0..70 {
        assert_eq!(field::<2>(EXPECTED, i), 0xc095 + i as u32);
    }
}

fn replace(rust: &mut Focus, pages: &mut [u8; image::SIZE], len: usize) {
    let roles: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x47555usize) };
    let keys: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x48025usize) };
    feed(rust, b"superkeys.map");
    for i in 0..len {
        let row = i / 6;
        let value = match len {
            774 => [0x104 + row as u16, 224, 1, 1, 1, 1][i % 6],
            420 if row >= 10 => 65535,
            60 => [5, 225, 6, 1, 1, 1][i % 6],
            _ => [4, 225, 1, 1, 1, 1][i % 6],
        };
        arg(rust, i, value);
    }
    assert_eq!(rust.push(b'\n'), Some(&b"\r\n.\r\n"[..]));
    image::save(rust, pages).unwrap();
    word(LENGTH, len as u32);
    word(INDEX, 0);
    put(COMMIT, 0);
    roles(MANAGER, c"superkeys.map".as_ptr().cast());
    assert_eq!(read(INDEX), len);
    assert_eq!(get(COMMIT), 2);
    for range in [84..84 + 1548, KEYMAP..KEYMAP + KEYS * 2] {
        for i in range {
            if get(IMAGE + i) != pages[i] {
                fail(b"replacement storage\0");
            }
        }
    }
    feed(rust, b"superkeys.map");
    expect(rust, 774);
    roles(MANAGER, c"superkeys.map".as_ptr().cast());
    assert_eq!(read(OUTPUT), 774);
    feed(rust, b"keymap.custom");
    expect(rust, KEYS);
    keys(0, c"keymap.custom".as_ptr().cast());
    assert_eq!(read(OUTPUT), KEYS);
    assert_eq!(get(COMMIT), 2);
    cold(pages);
}

fn cold(pages: &[u8; image::SIZE]) {
    let load: extern "C" fn(usize) = unsafe { core::mem::transmute(0x470c9usize) };
    let keys: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x48025usize) };
    let mut saved = [0u8; 2392];
    for (i, b) in saved.iter_mut().enumerate() {
        *b = get(MANAGER + i);
        put(MANAGER + i, 0);
    }
    put(COMMIT, 0);
    load(MANAGER);
    let mut boot = image::restore(pages).unwrap();
    feed(&mut boot, b"keymap.custom");
    expect(&mut boot, KEYS);
    keys(0, c"keymap.custom".as_ptr().cast());
    assert_eq!(read(OUTPUT), KEYS);
    assert_eq!(get(COMMIT), 0);
    for (i, b) in saved.into_iter().enumerate() {
        put(MANAGER + i, b);
    }
}

pub(super) fn exercise() {
    put(0x200113b6, 10);
    put(MANAGER - 2, 84);
    put(MANAGER - 1, 0);
    redirect(0x46c98, eol as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    for seed in 0..32 {
        compare_map(seed);
    }
    print(b"keymaps matched 192 cold role rebuilds\n\0");
    print(b"keymaps matched 160 live role replacements\n\0");
    print(b"keymaps matched 32 role tables\n\0");
}
