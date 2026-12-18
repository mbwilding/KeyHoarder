use super::*;
#[path = "batch.rs"]
mod batch;
#[path = "preferences.rs"]
mod preferences;

const STREAM: usize = 0x2000ca70;
const METHODS: usize = 0x2003f200;
const COVERAGE: usize = METHODS + 32;
const TX: usize = 0x2003d100;
const CAPACITY: usize = SIZE * 4;

extern "C" fn peek(at: usize) -> u32 {
    assert_eq!(at, STREAM);
    let i = read(INDEX);
    assert!(i <= read(LENGTH));
    if i == read(LENGTH) {
        b'\n' as u32
    } else {
        get(INPUT + i) as u32
    }
}

extern "C" fn take(at: usize) -> u32 {
    let value = peek(at);
    word(INDEX, read(INDEX) as u32 + 1);
    value
}

extern "C" fn byte(at: usize, value: u8) -> usize {
    assert_eq!(at, STREAM);
    let i = read(OUTPUT);
    assert!(i < CAPACITY);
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
    word(STREAM, METHODS as u32);
    word(METHODS, byte as *const () as u32);
    word(METHODS + 4, bytes as *const () as u32);
    word(INDEX, 0);
    word(LENGTH, 0);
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
    word(STREAM, saved.0);
    put(super::super::IO + 4, saved.1);
}

pub(super) fn queries(pages: &mut [u8], fresh: bool) {
    let mut rust = image::restore(pages).unwrap();
    if fresh {
        image::save(&mut rust, pages).unwrap();
    }
    let commits = get(COMMIT);
    for (entry, name) in [
        (0x48405usize, c"settings.crc"),
        (0x48405, c"settings.version"),
        (0x48405, c"settings.valid?"),
        (0x48405, c"settings.defaultLayer"),
        (0x484f9, c"eeprom.free"),
        (0x484f9, c"eeprom.contents"),
    ] {
        compare(&mut rust, entry, name, b"");
        assert_eq!(get(COMMIT), commits);
    }
}

fn compare(rust: &mut Focus, entry: usize, name: &core::ffi::CStr, args: &[u8]) {
    let handler: extern "C" fn(usize, *const u8) -> u32 = unsafe { core::mem::transmute(entry) };
    assert!(args.len() <= CAPACITY);
    word(OUTPUT, 0);
    word(INDEX, 0);
    word(LENGTH, args.len() as u32);
    for (i, &b) in args.iter().enumerate() {
        put(INPUT + i, b);
    }
    let manager = match name.to_bytes() {
        b"superkeys.map" => roles::MANAGER,
        _ if entry == 0x45b31 => combos::MANAGER,
        _ if matches!(entry, 0x44ab1 | 0x44fe5) => shift::OBJECT,
        _ if matches!(entry, 0x499c1 | 0x4acad | 0x46a99) => crate::timings::INSTANCE,
        _ => 0,
    };
    assert_eq!(handler(manager, name.as_ptr().cast()), 1);
    assert_eq!(read(INDEX), args.len());
    feed(rust, name.to_bytes());
    if !args.is_empty() {
        feed(rust, b" ");
        feed(rust, args);
    }
    let mut reply = rust.push_stream(b'\n').unwrap();
    let body = read(OUTPUT);
    let end = b"\r\n.\r\n";
    let mut pos = 0;
    loop {
        let packet = reply.next_packet(64);
        for &b in packet {
            assert_eq!(
                b,
                if pos < body {
                    get(TX + pos)
                } else {
                    end[pos - body]
                }
            );
            pos += 1;
        }
        if packet.len() < 64 {
            break;
        }
    }
    assert_eq!(pos, body + end.len());
    if let Some(i) = image::backup_commands().position(|cmd| cmd.as_bytes() == name.to_bytes()) {
        let flag = if args.is_empty() { 1 } else { 2 };
        put(COVERAGE + i, get(COVERAGE + i) | flag);
    }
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
            let (entry, name, args) = if value == 0 {
                (0x48025, c"keymap.onlyCustom", &digits[4..])
            } else if value == 1 {
                (
                    0x48025,
                    c"keymap.onlyCustom",
                    if only { &b"1"[..] } else { &b"0"[..] },
                )
            } else {
                (0x48405, c"settings.defaultLayer", &digits[..])
            };
            compare(&mut rust, entry, name, args);
            assert!(store.capture(&mut rust, value.into()).unwrap());
            for (i, &v) in store.buffer()[..4].iter().enumerate() {
                assert_eq!(get(IMAGE + i), v);
            }
            compare(&mut rust, 0x48405, c"settings.valid?", b"");
            compare(&mut rust, 0x48405, c"settings.defaultLayer", b"");
            compare(&mut rust, 0x48025, c"keymap.onlyCustom", b"");
            assert_eq!(get(COMMIT), 1);
        }
    }
    print(b"seal matched 1034 decimal edits and 3102 readbacks\n\0");
}

fn decimal(out: &mut [u8], value: u16) -> usize {
    let mut pos = if value < 10 {
        0
    } else {
        decimal(out, value / 10)
    };
    out[pos] = b'0' + (value % 10) as u8;
    pos += 1;
    pos
}

#[inline(never)]
pub(super) fn tables(pages: &mut [u8; image::SIZE]) {
    crate::with_hooks([(0x482b0, allocate as *const ())], || uploads(pages));
    preferences::exercise(pages);
    preferences::other(pages);
}

fn uploads(pages: &[u8; image::SIZE]) {
    let mut rust = image::restore(pages).unwrap();
    let mut store = image::eeprom::Eeprom::begin(*pages);
    let mut args = [0; CAPACITY];
    put(header::VALID, 0);
    for (macros, entry, name, offset, size, reserve, count) in [
        (
            true,
            0x462ed,
            c"macros.map",
            START,
            SIZE,
            0x46049usize,
            SIZE,
        ),
        (
            false,
            0x48025,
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
            compare(&mut rust, entry, name, &args[..used]);
            assert!(store.capture(&mut rust, len as u32).unwrap());
            for i in offset..offset + size {
                assert_eq!(get(IMAGE + i), store.buffer()[i]);
            }
            compare(&mut rust, entry, name, b"");
            if let Some(n) = prefix {
                assert_eq!(read(OUTPUT) + 5, count * 2 + n + 5);
            }
            let mut cold = image::restore(store.buffer()).unwrap();
            compare(&mut cold, entry, name, b"");
            compare(&mut rust, 0x48405, c"settings.valid?", b"");
            assert_eq!(get(COMMIT), 1);
        }
    }
    batch::exercise(pages, false);
    print(b"seal matched 40 serial table transfers and 80 readbacks\n\0");
}

pub(super) fn timed(pages: &[u8; image::SIZE]) {
    batch::exercise(pages, true);
}
