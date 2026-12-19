use super::*;
#[path = "fixture.rs"]
mod fixture;
use fixture::decimal;
#[path = "batch.rs"]
mod batch;
#[path = "preferences.rs"]
mod preferences;
#[path = "stalls.rs"]
mod stalls;

const STREAM: usize = 0x2000ca70;
const METHODS: usize = 0x2003f200;
const COVERAGE: usize = METHODS + 32;
const PAIRS: usize = METHODS + 80;
const RX: usize = INPUT - 64;
const TX: usize = 0x2003d100;
const CAPACITY: usize = SIZE * 4;

extern "C" fn available(at: usize) -> u32 {
    assert_eq!(at, STREAM);
    (read(LENGTH) - read(INDEX)) as u32
}

extern "C" fn peek(at: usize) -> u32 {
    assert_eq!(at, STREAM);
    let i = read(INDEX);
    assert!(i <= read(LENGTH));
    if i == read(LENGTH) {
        u32::MAX
    } else {
        get(RX + i) as u32
    }
}

extern "C" fn take(at: usize) -> u32 {
    let value = peek(at);
    if value != u32::MAX {
        word(INDEX, read(INDEX) as u32 + 1);
    }
    value
}

extern "C" fn byte(at: usize, value: u8) -> usize {
    assert_eq!(at, STREAM);
    let i = read(OUTPUT);
    assert!(i < METHODS - TX);
    put(TX + i, value);
    word(OUTPUT, (i + 1) as u32);
    1
}

extern "C" fn bytes(at: usize, src: usize, len: usize) -> usize {
    for i in 0..len {
        byte(at, get(src + i));
    }
    len
}

pub(super) fn install() -> (u32, u8) {
    let saved = (read(STREAM) as u32, get(super::super::IO + 4));
    put(super::super::IO + 4, 0);
    assert_eq!(image::backup_commands().count(), 43);
    for i in 0..43 {
        put(COVERAGE + i, 0);
    }
    word(PAIRS, 0);
    word(STREAM, METHODS as u32);
    word(METHODS, byte as *const () as u32);
    word(METHODS + 4, bytes as *const () as u32);
    word(INDEX, 0);
    word(LENGTH, 0);
    word(METHODS + 12, available as *const () as u32);
    word(METHODS + 16, take as *const () as u32);
    word(METHODS + 20, peek as *const () as u32);
    saved
}

pub(super) fn restore(saved: (u32, u8)) {
    for (i, name) in image::backup_commands().enumerate() {
        if get(COVERAGE + i) != 3 {
            for b in name.bytes() {
                print(&[b, 0]);
            }
            fail(b" missing serial comparison\0");
        }
    }
    print(b"seal covered 43 backup commands in both directions\n\0");
    if cfg!(feature = "bazecor-template") {
        assert_eq!(read(PAIRS), 9296);
        print(b"seal matched 9296 queued command pairs\n\0");
    } else {
        assert_eq!(read(PAIRS), 9060);
        print(b"seal matched 9060 queued command pairs\n\0");
    }
    word(STREAM, saved.0);
    put(super::super::IO + 4, saved.1);
}

pub(super) fn queries(pages: &mut [u8], fresh: bool) {
    let mut rust = image::restore(pages).unwrap();
    if fresh {
        image::save(&mut rust, pages).unwrap();
    }
    let commits = get(COMMIT);
    for name in [
        c"settings.crc",
        c"settings.version",
        c"settings.valid?",
        c"settings.defaultLayer",
        c"eeprom.free",
        c"eeprom.contents",
    ] {
        compare(&mut rust, name, b"");
        assert_eq!(get(COMMIT), commits);
    }
}

fn compare(rust: &mut Focus, name: &core::ffi::CStr, args: &[u8]) -> usize {
    let mut len = 0;
    let space: &[u8] = if args.is_empty() { b"" } else { b" " };
    for field in [name.to_bytes(), space, args] {
        assert!(len + field.len() < LENGTH - RX);
        feed(rust, field);
        for &b in field {
            put(RX + len, b);
            len += 1;
        }
    }
    put(RX + len, b'\n');
    len += 1;
    let next = [c"settings.version", c"settings.crc", c"eeprom.free"][len % 3];
    let end = len + next.to_bytes().len() + 1;
    assert!(end <= LENGTH - RX);
    for (i, &b) in next.to_bytes().iter().enumerate() {
        put(RX + len + i, b);
    }
    put(RX + end - 1, b'\n');
    word(OUTPUT, 0);
    word(INDEX, 0);
    word(LENGTH, end as u32);
    frame(rust, name, len);
    let first = read(OUTPUT);
    feed(rust, next.to_bytes());
    frame(rust, next, end);
    let output = read(OUTPUT);
    cycle();
    assert_eq!(read(INDEX), end);
    assert_eq!(read(OUTPUT), output);
    word(PAIRS, read(PAIRS) as u32 + 1);
    if let Some(i) = image::backup_commands().position(|cmd| cmd.as_bytes() == name.to_bytes()) {
        let flag = if args.is_empty() { 1 } else { 2 };
        put(COVERAGE + i, get(COVERAGE + i) | flag);
    }
    first
}

fn cycle() {
    assert_eq!(read(STREAM), METHODS);
    assert_eq!(read(METHODS + 12), available as *const () as usize);
    let run: extern "C" fn() -> u32 = unsafe { core::mem::transmute(0x48615usize) };
    assert_eq!(run(), 0);
}

fn frame(rust: &mut Focus, name: &core::ffi::CStr, end: usize) {
    let mut pos = read(OUTPUT);
    cycle();
    assert_eq!(read(INDEX), end);
    let mut reply = rust.push_stream(b'\n').unwrap();
    let frame = read(OUTPUT);
    loop {
        let packet = reply.next_packet(64);
        for &b in packet {
            if pos >= frame || b != get(TX + pos) {
                print(name.to_bytes_with_nul());
                fail(b" frame mismatch\0");
            }
            pos += 1;
        }
        if packet.len() < 64 {
            break;
        }
    }
    assert_eq!(pos, frame);
}

pub(super) fn edits(pages: &mut [u8; image::SIZE]) {
    redirect(0x2e718, no as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    put(0x20011dbc, 2);
    put(0x20011db9, 10);
    pages[..4].fill(255);
    image::seal(pages).unwrap();
    for only in [false, true] {
        pages[0] = if only { 128 } else { 0 };
        let mut rust = image::restore(pages).unwrap();
        let mut store = image::eeprom::Eeprom::begin(*pages);
        for (i, &v) in pages[..4].iter().enumerate() {
            put(header::HEADER + i, v);
            put(IMAGE + i, v);
        }
        put(header::VALID, 0);
        for value in (0..512u16).chain([999, 1000, 32767, 32768, 65535]) {
            put(COMMIT, 0);
            put(header::MOVED, 255);
            let mut digits = [b'0'; 5];
            let mut n = value;
            for digit in digits.iter_mut().rev() {
                *digit += (n % 10) as u8;
                n /= 10;
            }
            let (name, args) = if value == 0 {
                (c"keymap.onlyCustom", &digits[4..])
            } else if value == 1 {
                (
                    c"keymap.onlyCustom",
                    if only { &b"1"[..] } else { &b"0"[..] },
                )
            } else {
                (c"settings.defaultLayer", &digits[..])
            };
            compare(&mut rust, name, args);
            assert!(store.capture(&mut rust, value.into()).unwrap());
            for (i, &v) in store.buffer()[..4].iter().enumerate() {
                assert_eq!(get(IMAGE + i), v);
            }
            compare(&mut rust, c"settings.valid?", b"");
            compare(&mut rust, c"settings.defaultLayer", b"");
            compare(&mut rust, c"keymap.onlyCustom", b"");
            assert_eq!(get(COMMIT), 1);
        }
    }
    print(b"seal matched 1034 decimal edits and 3102 readbacks\n\0");
}

#[inline(never)]
pub(super) fn tables(pages: &mut [u8; image::SIZE]) {
    crate::with_hooks([(0x482b0, allocate as *const ())], || uploads(pages));
    preferences::exercise(pages);
    stalls::exercise(pages);
    preferences::other(pages);
    modes(pages);
}

const MODE: usize = 0x20009bc6;
const MODES: usize = 0x20011e20;
const RESERVED: usize = 0x20009bc9;

fn modes(pages: &[u8; image::SIZE]) {
    put(MODES, 11);
    put(RESERVED, 3);
    put(MODE, 0);
    put(COMMIT, 0);
    crate::with_hooks(
        [(0x49098, no as *const ()), (0x4b00c, no as *const ())],
        || {
            let mut rust = image::restore(pages).unwrap();
            let mut store = image::eeprom::Eeprom::begin(*pages);
            let mut digits = [0; 5];
            let mut expected = 0;
            for value in (0..=512u16).chain([65535]) {
                let n = decimal(&mut digits, value);
                compare(&mut rust, c"led.mode", &digits[..n]);
                if (value as u8) < 11 {
                    expected = value as u8;
                }
                assert_eq!(get(MODE), expected);
                assert!(!store.capture(&mut rust, value.into()).unwrap());
                compare(&mut rust, c"led.mode", b"");
            }
            for initial in 0..11 {
                for action in [b"next".as_slice(), b"previous"] {
                    let n = decimal(&mut digits, initial);
                    compare(&mut rust, c"led.mode", &digits[..n]);
                    compare(&mut rust, c"led.mode", action);
                    compare(&mut rust, c"led.mode", b"");
                    assert!(!store.capture(&mut rust, 0).unwrap());
                }
            }
        },
    );
    assert_eq!(get(COMMIT), 0);
    print(b"seal matched 514 numeric modes and 22 direction changes\n\0");
}

fn uploads(pages: &[u8; image::SIZE]) {
    let mut rust = image::restore(pages).unwrap();
    let mut store = image::eeprom::Eeprom::begin(*pages);
    let mut args = [0; CAPACITY];
    put(header::VALID, 0);
    for (macros, name, offset, size, reserve, count) in [
        (true, c"macros.map", START, SIZE, 0x46049usize, SIZE),
        (
            false,
            c"keymap.custom",
            KEYMAP,
            KEYS * 2,
            0x47ee1usize,
            KEYS,
        ),
    ] {
        for i in offset..offset + size {
            put(IMAGE + i, pages[i]);
        }
        let setup: extern "C" fn(u32) = unsafe { core::mem::transmute(reserve) };
        setup(if macros { SIZE as u32 } else { 10 });
        let lengths = [
            count,
            2,
            3,
            4,
            15,
            16,
            31,
            32,
            63,
            64,
            65,
            127,
            128,
            255,
            256,
            count - 1,
            count,
        ];
        for (len, prefix) in lengths
            .into_iter()
            .map(|n| (n, None))
            .chain((58..=60).map(|n| (count, Some(n))))
        {
            let mut used = 0;
            for i in 0..len {
                if i != 0 {
                    args[used] = b' ';
                    used += 1;
                }
                let value = if let Some(n) = prefix {
                    if i < n { 11 } else { 0 }
                } else if macros {
                    if i + 2 >= len { 0 } else { 11 }
                } else {
                    [0, 65535, 0x104, 5, 0xe5, 0x48e9, 0x1b, 0x404][(i + len) % 8]
                };
                used += decimal(&mut args[used..], value);
            }
            put(COMMIT, 0);
            compare(&mut rust, name, &args[..used]);
            assert!(store.capture(&mut rust, len as u32).unwrap());
            for i in offset..offset + size {
                assert_eq!(get(IMAGE + i), store.buffer()[i]);
            }
            let frame = compare(&mut rust, name, b"");
            if let Some(n) = prefix {
                assert_eq!(frame, count * 2 + n + 5);
            }
            let mut cold = image::restore(store.buffer()).unwrap();
            compare(&mut cold, name, b"");
            compare(&mut rust, c"settings.valid?", b"");
            assert_eq!(get(COMMIT), 1);
        }
    }
    batch::exercise(pages, false);
    print(b"seal matched 40 serial table transfers and 80 readbacks\n\0");
}

pub(super) fn timed(pages: &[u8; image::SIZE]) {
    batch::exercise(pages, true);
    fragments(pages);
}

fn fragments(pages: &[u8; image::SIZE]) {
    let mut rust = image::restore(pages).unwrap();
    let mut cuts = 0;
    let commits = get(COMMIT);
    let end = b"\r\n.\r\n";
    for (name, expected) in [
        (b"settings.crc".as_slice(), b"7418/7418".as_slice()),
        (b"settings.valid?", b"false "),
        (b"eeprom.free", b"-6856 "),
    ] {
        for (i, &b) in name.iter().enumerate() {
            put(RX + i, b);
        }
        put(RX + name.len(), b'\n');
        for split in 1..=name.len() {
            word(OUTPUT, 0);
            word(INDEX, 0);
            word(LENGTH, split as u32);
            feed(&mut rust, &name[..split]);
            cycle();
            assert_eq!(read(INDEX), split);
            assert_eq!(read(OUTPUT), end.len());
            word(LENGTH, (name.len() + 1) as u32);
            feed(&mut rust, &name[split..]);
            cycle();
            assert_eq!(read(INDEX), name.len() + 1);
            assert_eq!(read(OUTPUT), end.len() * 2);
            for (i, &b) in end.iter().cycle().take(end.len() * 2).enumerate() {
                assert_eq!(get(TX + i), b);
            }
            let mut reply = rust.push_stream(b'\n').unwrap();
            let packet = reply.next_packet(64);
            assert_eq!(packet.strip_suffix(end), Some(expected));
            assert_eq!(get(COMMIT), commits);
            cuts += 1;
        }
    }
    assert_eq!(cuts, 38);
    print(b"seal confirmed 38 interrupted command names\n\0");
}
