use super::*;
use image::eeprom::{Eeprom, Operation, Outcome};

const TABLES: [(usize, &core::ffi::CStr, usize, u8); 6] = [
    (0x462ed, c"macros.map", SIZE, 1),
    (0x48025, c"keymap.custom", KEYS, 1),
    (0x47555, c"superkeys.map", 774, 2),
    (0x45b31, c"combos.map", 289, 33),
    (0x407dd, c"palette", 64, 1),
    (0x3fea9, c"colormap.map", 1780, 1),
];

fn value(table: usize, i: usize) -> u16 {
    match table {
        0 if i + 2 >= SIZE => 0,
        0 => 11,
        1 => [53980, 4, 53981, 65535, 0x104, 0x48e9][i % 6],
        2 => [4, 224, 1, 1, 1, 1][i % 6],
        3 if i == 0 => 32,
        3 => [1, 2, 0, 0, 0, 0, 0, 0, 4][(i - 1) % 9],
        4 => (i * 17) as u8 as u16,
        _ => (i * 7 % 16) as u16,
    }
}

#[inline(never)]
fn replay(pages: &[u8; image::SIZE], start: usize, reverse: bool) {
    let mut rust = image::restore(pages).unwrap();
    let mut store = Eeprom::begin(*pages);
    assert_eq!(store.poll(0), Operation::Idle);
    for (i, &b) in pages.iter().enumerate() {
        put(IMAGE + i, b);
    }
    colour::initialise();
    combos::initialise(pages);
    roles::initialise();
    let load: extern "C" fn(usize) = unsafe { core::mem::transmute(0x470c9usize) };
    unsafe {
        core::ptr::write_bytes(roles::MANAGER as *mut u8, 0, 2392);
    }
    load(roles::MANAGER);
    put(header::VALID, 0);
    let mut args = [0; CAPACITY];
    for step in 0..6 {
        let index = (start + if reverse { 6 - step } else { step }) % 6;
        let (entry, name, len, commits) = TABLES[index];
        let mut used = 0;
        for i in 0..len {
            if i != 0 {
                args[used] = b' ';
                used += 1;
            }
            used += decimal(&mut args[used..], value(index, i));
        }
        put(COMMIT, 0);
        compare(&mut rust, entry, name, &args[..used]);
        assert_eq!(get(COMMIT), commits);
        assert!(store.capture(&mut rust, step as u32).unwrap());
        for (i, &b) in store.buffer().iter().enumerate() {
            assert_eq!(get(IMAGE + i), b);
        }
        assert_eq!(store.pages(), pages);
        compare(&mut rust, entry, name, b"");
        assert_eq!(get(COMMIT), commits);
    }
    assert_eq!(store.poll(1005), Operation::Idle);
    assert_eq!(store.poll(1006), Operation::Erase);
    assert_eq!(store.finish(Outcome::Completed), Operation::Write);
    assert_eq!(store.finish(Outcome::Completed), Operation::Idle);
    assert_eq!(store.buffer(), store.pages());
    let mut cold = image::restore(store.pages()).unwrap();
    for (entry, name, _, _) in TABLES {
        compare(&mut rust, entry, name, b"");
        compare(&mut cold, entry, name, b"");
    }
}

pub(super) fn exercise(pages: &[u8; image::SIZE]) {
    let hooks = [0x44054, 0x44068, 0x4b9ac, 0x49098];
    let saved = hooks.map(|at| [read(at), read(at + 4)]);
    for at in hooks {
        redirect(at, no as *const ());
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    for start in 0..6 {
        for reverse in [false, true] {
            replay(pages, start, reverse);
        }
    }
    for (at, [a, b]) in hooks.into_iter().zip(saved) {
        word(at, a as u32);
        word(at + 4, b as u32);
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    print(b"seal matched 12 save orders and 72 complete buffers\n\0");
}
