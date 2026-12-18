use super::*;

const STREAM: usize = 0x2000ca70;
const METHODS: usize = 0x2003f000;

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
    assert!(i < SIZE);
    put(EXPECTED + i, value);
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
    word(OUTPUT, 0);
    word(INDEX, 0);
    word(LENGTH, args.len() as u32);
    for (i, &b) in args.iter().enumerate() {
        put(INPUT + i, b);
    }
    assert_eq!(handler(0, name.as_ptr().cast()), 1);
    assert_eq!(read(INDEX), args.len());
    feed(rust, name.to_bytes());
    if !args.is_empty() {
        feed(rust, b" ");
        feed(rust, args);
    }
    let reply = rust
        .push(b'\n')
        .unwrap()
        .strip_suffix(b"\r\n.\r\n")
        .unwrap();
    assert_eq!(read(OUTPUT), reply.len());
    for (i, &b) in reply.iter().enumerate() {
        assert_eq!(get(EXPECTED + i), b);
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
