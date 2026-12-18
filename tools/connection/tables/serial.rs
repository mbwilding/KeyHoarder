use super::*;

const STREAM: usize = 0x2000ca70;
const METHODS: usize = 0x2003f000;

extern "C" fn peek(at: usize) -> u32 {
    assert_eq!(at, STREAM);
    b'\n' as u32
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
        let handler: extern "C" fn(usize, *const u8) -> u32 =
            unsafe { core::mem::transmute(entry) };
        word(OUTPUT, 0);
        assert_eq!(handler(0, name.as_ptr().cast()), 1);
        feed(&mut rust, name.to_bytes());
        let reply = rust
            .push(b'\n')
            .unwrap()
            .strip_suffix(b"\r\n.\r\n")
            .unwrap();
        assert_eq!(read(OUTPUT), reply.len());
        for (i, &b) in reply.iter().enumerate() {
            assert_eq!(get(EXPECTED + i), b);
        }
        assert_eq!(get(COMMIT), commits);
    }
}
