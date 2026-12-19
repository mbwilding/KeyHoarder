#[path = "tables/colour.rs"]
mod colour;
#[path = "tables/layout.rs"]
mod layout;
use super::{
    fail, get, print, put,
    radio::{COMMIT, EEPROM, IMAGE, commit, no},
    redirect, word,
};

const START: usize = 4474;
const KEYMAP: usize = 1901;
const KEYS: usize = 800;
const SIZE: usize = 2048;
const TABLE: usize = IMAGE + START;
const INPUT: usize = 0x2003b000;
const EXPECTED: usize = INPUT + 2 * SIZE;
const LENGTH: usize = EXPECTED + 2 * SIZE;
const INDEX: usize = LENGTH + 4;
const OUTPUT: usize = INDEX + 4;
const SPACE: usize = OUTPUT + 4;
const CACHE: usize = 0x2001093e;

fn read(at: usize) -> usize {
    unsafe { core::ptr::read_volatile(at as *const u32) as usize }
}

extern "C" fn allocate(size: u32) -> u32 {
    match size as usize {
        SIZE => START as u32,
        1600 => KEYMAP as u32,
        _ => fail(b"table allocation\0"),
    }
}

extern "C" fn eol() -> u32 {
    u32::from(read(INDEX) == read(LENGTH))
}

fn field<const WIDTH: usize>(address: usize, index: usize) -> u32 {
    let at = address + index * WIDTH;
    if WIDTH == 1 {
        get(at) as u32
    } else {
        u16::from_be_bytes([get(at), get(at + 1)]) as u32
    }
}

extern "C" fn parse<const WIDTH: usize>() -> u32 {
    let index = read(INDEX);
    if index >= read(LENGTH) {
        fail(b"table argument\0");
    }
    word(INDEX, index as u32 + 1);
    field::<WIDTH>(INPUT, index)
}

extern "C" fn number<const WIDTH: usize>(_: usize, value: u32, base: u32) {
    let index = read(OUTPUT);
    if base != 10 || index >= SIZE || get(SPACE) != 0 || value != field::<WIDTH>(EXPECTED, index) {
        fail(b"table decimal\0");
    }
    put(SPACE, 1);
}

extern "C" fn space(_: usize, value: u32) {
    if get(SPACE) != 1 || value != 32 {
        fail(b"table space\0");
    }
    word(OUTPUT, read(OUTPUT) as u32 + 1);
    put(SPACE, 0);
}

fn compare<const WIDTH: usize>(len: usize, offsets: &[usize]) {
    let (entry, cmd, table, size) = if WIDTH == 1 {
        (0x462edusize, c"macros.map", TABLE, SIZE)
    } else {
        (0x48025usize, c"keymap.custom", IMAGE + KEYMAP, KEYS * 2)
    };
    let focus: extern "C" fn(usize, *const u8) -> u32 = unsafe { core::mem::transmute(entry) };
    let mut dirty = false;
    for i in 0..len * WIDTH {
        dirty |= get(EXPECTED + i) != get(INPUT + i);
        put(EXPECTED + i, get(INPUT + i));
    }
    put(COMMIT, 0);
    put(EEPROM + 9, 0);
    word(LENGTH, len as u32);
    word(INDEX, 0);
    word(OUTPUT, 0);
    put(SPACE, 0);
    focus(0, cmd.as_ptr().cast());
    if read(INDEX) != len || get(COMMIT) != 1 || get(EEPROM + 9) != dirty as u8 {
        fail(b"table upload\0");
    }
    for i in 0..size {
        if get(table + i) != get(EXPECTED + i) {
            fail(b"table buffer\0");
        }
    }
    assert_eq!((get(table - 1), get(table + size)), (0x55, 0xaa));
    for (i, &pos) in offsets.iter().enumerate() {
        assert_eq!(
            unsafe { core::ptr::read_volatile((CACHE + 2 * i) as *const u16) },
            pos as u16
        );
    }
    focus(0, cmd.as_ptr().cast());
    if read(OUTPUT) != size / WIDTH || get(SPACE) != 0 || get(COMMIT) != 1 {
        fail(b"table readback\0");
    }
}

pub fn exercise() {
    for (at, target) in [
        (0x482b0, allocate as *const ()),
        (0x486a0, no as *const ()),
        (0x45f28, eol as *const ()),
        (0x3d6d4, parse::<1> as *const ()),
        (0x3d618, number::<1> as *const ()),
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
    super::with_hooks(
        [
            (0x46068, capture_tap as *const ()),
            (0x2e720, no as *const ()),
            (0x4a1d4, no as *const ()),
        ],
        || shortened_macros(reserve),
    );
    layout::exercise();
    colour::exercise();
}

const TAP: usize = SPACE + 1;
extern "C" fn capture_tap(key: u32, state: u32, explicit: u32) {
    assert_eq!((get(TAP), state, explicit), (0, 3, 0));
    put(TAP, key as u8);
}

fn shortened_macros(reserve: extern "C" fn(u32)) {
    use keyboard_engine::macros::Player;
    const PROGRAMS: usize = 61;
    for width in [3, 4] {
        let full: [usize; PROGRAMS + 2] =
            core::array::from_fn(|id| (id * width).min(PROGRAMS * width + 1));
        let play: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x46101usize) };
        let mut player = Player::default();
        for keep in 1..PROGRAMS {
            for id in 0..PROGRAMS {
                let key = if id == 0 { 9 } else { 10 };
                let program = [9, 8, key, 0];
                for (i, &byte) in program[4 - width..].iter().enumerate() {
                    put(INPUT + id * width + i, byte);
                }
            }
            put(INPUT + PROGRAMS * width, 0);
            compare::<1>(PROGRAMS * width + 1, &full);
            let len = keep * width + 1;
            put(INPUT + len - 1, 0);
            let mut warm = full;
            warm[keep + 1] = len;
            compare::<1>(len, &warm);
            for cold in [false, true] {
                if cold {
                    for i in 0..2 * full.len() {
                        put(CACHE + i, 0);
                    }
                    reserve(SIZE as u32);
                    for (id, offset) in warm.into_iter().enumerate() {
                        let actual =
                            unsafe { core::ptr::read_volatile((CACHE + 2 * id) as *const u16) };
                        assert_eq!(actual as usize, if id <= keep + 1 { offset } else { 0 });
                    }
                }
                let map = unsafe { core::slice::from_raw_parts(TABLE as *const u8, SIZE) };
                for id in 0..PROGRAMS {
                    put(TAP, 0);
                    play(0, id as u32);
                    let expected = if id == keep || (width == 3 && id == keep + 1) {
                        0
                    } else if id == 0 || (cold && id > keep + 1) {
                        9
                    } else {
                        10
                    };
                    assert_eq!(get(TAP), expected);
                    assert_eq!(player.start(map, id as u8, 0), id < keep);
                    if id < keep {
                        use keyboard_engine::macros::Event;
                        for pressed in [true, false] {
                            assert_eq!(
                                player.poll(map, 0),
                                Some(Event::Key {
                                    code: u16::from(expected),
                                    pressed,
                                    report: true
                                })
                            );
                        }
                        assert_eq!(player.poll(map, 0), Some(Event::End));
                    }
                }
            }
        }
    }
    print(b"macros checked 120 shortened tables and 14640 playback comparisons\n\0");
}
