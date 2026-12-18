use super::{
    fail, get, print, put,
    radio::{COMMIT, EEPROM, IMAGE, commit, no},
    redirect, word,
};

const START: usize = 4474;
const SIZE: usize = 2048;
const TABLE: usize = IMAGE + START;
const INPUT: usize = 0x20038000;
const EXPECTED: usize = INPUT + SIZE;
const LENGTH: usize = EXPECTED + SIZE;
const INDEX: usize = LENGTH + 4;
const OUTPUT: usize = INDEX + 4;
const SPACE: usize = OUTPUT + 4;
const CACHE: usize = 0x2001093e;

fn read(at: usize) -> usize {
    unsafe { core::ptr::read_volatile(at as *const u32) as usize }
}

extern "C" fn allocate(size: u32) -> u32 {
    assert_eq!(size as usize, SIZE);
    START as u32
}

extern "C" fn eol() -> u32 {
    u32::from(read(INDEX) == read(LENGTH))
}

extern "C" fn parse() -> u32 {
    let index = read(INDEX);
    if index >= read(LENGTH) {
        fail(b"macro argument\0");
    }
    word(INDEX, index as u32 + 1);
    get(INPUT + index) as u32
}

extern "C" fn number(_: usize, value: u32, base: u32) {
    let index = read(OUTPUT);
    if base != 10 || index >= SIZE || get(SPACE) != 0 || value != get(EXPECTED + index) as u32 {
        fail(b"macro decimal\0");
    }
    put(SPACE, 1);
}

extern "C" fn space(_: usize, value: u32) {
    if get(SPACE) != 1 || value != 32 {
        fail(b"macro space\0");
    }
    word(OUTPUT, read(OUTPUT) as u32 + 1);
    put(SPACE, 0);
}

fn compare(len: usize) {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x462edusize) };
    let mut dirty = false;
    for i in 0..len {
        dirty |= get(EXPECTED + i) != get(INPUT + i);
        put(EXPECTED + i, get(INPUT + i));
    }
    put(COMMIT, 0);
    put(EEPROM + 9, 0);
    word(LENGTH, len as u32);
    word(INDEX, 0);
    word(OUTPUT, 0);
    put(SPACE, 0);
    focus(0, c"macros.map".as_ptr().cast());
    if read(INDEX) != len || get(COMMIT) != 1 || get(EEPROM + 9) != dirty as u8 {
        fail(b"macro upload\0");
    }
    for i in 0..SIZE {
        if get(TABLE + i) != get(EXPECTED + i) {
            fail(b"macro buffer\0");
        }
    }
    assert_eq!((get(TABLE - 1), get(TABLE + SIZE)), (0x55, 0xaa));
    for (i, pos) in [0, len - 1, len].into_iter().enumerate() {
        assert_eq!(
            unsafe { core::ptr::read_volatile((CACHE + 2 * i) as *const u16) },
            pos as u16
        );
    }
    focus(0, c"macros.map".as_ptr().cast());
    if read(OUTPUT) != SIZE || get(SPACE) != 0 || get(COMMIT) != 1 {
        fail(b"macro readback\0");
    }
}

pub fn exercise() {
    for (at, target) in [
        (0x482b0, allocate as *const ()),
        (0x486a0, no as *const ()),
        (0x45f28, eol as *const ()),
        (0x3d6d4, parse as *const ()),
        (0x3d618, number as *const ()),
        (0x3d54e, space as *const ()),
        (0x3f640, commit as *const ()),
    ] {
        redirect(at, target);
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    word(EEPROM, IMAGE as u32);
    word(EEPROM + 4, 8192);
    put(TABLE - 1, 0x55);
    put(TABLE + SIZE, 0xaa);
    for i in 0..SIZE {
        let byte = if i < 2 { 0 } else { i as u8 };
        put(TABLE + i, byte);
        put(EXPECTED + i, byte);
    }
    let reserve: extern "C" fn(u32) = unsafe { core::mem::transmute(0x46049usize) };
    reserve(SIZE as u32);
    for len in 2..=SIZE {
        if len > 2 {
            put(INPUT + len - 3, 11);
        }
        put(INPUT + len - 2, 0);
        put(INPUT + len - 1, 0);
        compare(len);
    }
    put(INPUT, 8);
    put(INPUT + 2, 0);
    put(INPUT + 3, 0);
    for key in 0..=255 {
        put(INPUT + 1, key);
        compare(4);
    }
    print(b"macros matched 2303 uploads and readbacks\n\0");
}
