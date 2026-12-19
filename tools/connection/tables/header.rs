use super::*;

pub(super) const HEADER: usize = 0x20011dc2;
pub(super) const USED: usize = 6856;
const LAYERS: usize = 0x20009b06;
pub(super) const MOVED: usize = SPACE + 12;

extern "C" fn move_to(layer: u32) {
    assert_eq!(get(MOVED), 255);
    put(MOVED, layer as u8);
}

pub(super) fn exercise() {
    redirect(0x44760, move_to as *const ());
    redirect(0x4822c, eol as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    put(0x20011dbc, 2);
    let mut pages = [0xff; image::SIZE];
    image::save(&mut Focus::default(), &mut pages).unwrap();
    for flag in [0, 128] {
        for initial in [3, 126, 127] {
            pages[0] = initial | flag;
            for i in 0..4 {
                put(HEADER + i, pages[i]);
                put(IMAGE + i, pages[i]);
            }
            let mut rust = image::restore(&pages).unwrap();
            for only in [1, 0, 1] {
                scalar(
                    &mut rust,
                    &mut pages,
                    c"keymap.onlyCustom",
                    only,
                    0x48025,
                    0,
                    0..4,
                );
                assert_eq!(get(LAYERS), if only == 1 { 10 } else { 12 });
            }
            for only in [0, 1] {
                scalar(
                    &mut rust,
                    &mut pages,
                    c"keymap.onlyCustom",
                    only,
                    0x48025,
                    0,
                    0..4,
                );
                for value in 0..512 {
                    put(MOVED, 255);
                    scalar(
                        &mut rust,
                        &mut pages,
                        c"settings.defaultLayer",
                        value,
                        0x48405,
                        0,
                        0..4,
                    );
                    let byte = value as u8;
                    assert_eq!(get(MOVED), if byte < get(LAYERS) { byte } else { 255 });
                }
            }
        }
    }
    for layer in [10u8, 11] {
        put(HEADER, layer);
        put(IMAGE, layer);
        pages[0] = layer;
        let mut rust = image::restore(&pages).unwrap();
        feed(&mut rust, b"keymap.onlyCustom");
        arg(&mut rust, 0, 1);
        ack(&mut rust);
        image::save(&mut rust, &mut pages).unwrap();
        word(INDEX, 0);
        word(LENGTH, 1);
        let focus: extern "C" fn(usize, *const u8) -> u32 =
            unsafe { core::mem::transmute(0x48025usize) };
        focus(0, c"keymap.onlyCustom".as_ptr().cast());
        assert_eq!(get(IMAGE), 128 | layer);
        assert_eq!(pages[0], 128);
        pages[0] = get(IMAGE);
        assert!(matches!(image::restore(&pages),Err(image::Error::Layer(value)) if value==layer));
    }
    print(b"header confirmed 2 invalid stock layer transitions\n\0");
    print(b"header matched 6144 layer edits and 30 mode switches\n\0");
}

const SEALED: usize = HEADER - 2;
pub(super) const VALID: usize = HEADER - 1;
const CRC: usize = HEADER + 4;
const NEXT: usize = 0x20009bc4;

extern "C" fn begin(at: usize, bytes: u32) {
    assert_eq!(at, EEPROM);
    assert_eq!(bytes, 8192);
    word(at, IMAGE as u32);
    word(at + 4, bytes);
}

fn half(at: usize) -> u16 {
    u16::from_le_bytes([get(at), get(at + 1)])
}
pub(super) fn set_half(at: usize, n: u16) {
    let [a, b] = n.to_le_bytes();
    put(at, a);
    put(at + 1, b);
}

pub(super) fn seal() {
    redirect(0x3f518, begin as *const ());
    let original = [read(0x3f640), read(0x3f644)];
    redirect(0x3f640, commit as *const ());
    redirect(0x44760, move_to as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    let regular: extern "C" fn(u32) -> u32 = unsafe { core::mem::transmute(0x482b1usize) };
    let append: extern "C" fn(u32) -> u32 = unsafe { core::mem::transmute(0x482e9usize) };
    let init: extern "C" fn() = unsafe { core::mem::transmute(0x48245usize) };
    let finish: extern "C" fn() = unsafe { core::mem::transmute(0x48395usize) };
    let cycle: extern "C" fn() -> u32 = unsafe { core::mem::transmute(0x483f1usize) };
    put(IMAGE + 4, 0x5a);
    let stored: extern "C" fn() -> u32 = unsafe { core::mem::transmute(0x4829dusize) };
    put(SEALED, 0);
    set_half(CRC, 0);
    set_half(NEXT, 4);
    let mut used = 4;
    for n in [
        80, 1548, 1, 16, 10, 1, 1, 234, 1, 5, 1600, 64, 890, 5, 14, 2048,
    ] {
        assert_eq!(regular(n), used);
        used += n;
    }
    let partial = half(CRC);
    for n in [326, 4, 4] {
        assert_eq!(append(n), used);
        used += n;
        assert_eq!(half(CRC), partial);
    }
    assert_eq!(used as usize, USED);
    assert_eq!(half(NEXT) as usize, USED);
    let mut pages = [0xff; image::SIZE];
    image::save(&mut Focus::default(), &mut pages).unwrap();
    let saved = serial::install();
    let mut accepted = 0;
    let mut blocked_moves = 0;
    for version in 0..=255u8 {
        for flags in 0..=255u8 {
            for crc in [0xffff, image::LAYOUT_CRC, image::LAYOUT_CRC ^ 1] {
                let [a, b] = crc.to_le_bytes();
                let input = [flags, version, a, b];
                pages[..4].copy_from_slice(&input);
                for (i, v) in input.into_iter().enumerate() {
                    put(IMAGE + i, v);
                }
                put(SEALED, 0);
                put(VALID, 0);
                put(MOVED, 255);
                put(COMMIT, 0);
                set_half(CRC, partial);
                init();
                assert_eq!(stored(), 0);
                finish();
                assert_eq!(cycle(), 0);
                assert_eq!(half(CRC), image::LAYOUT_CRC);
                let new = version == 255;
                let ok = new || version == 1;
                let replace = ok && crc == 65535;
                assert_eq!(get(COMMIT), u8::from(new) + u8::from(replace));
                assert_eq!(get(VALID), u8::from(replace));
                assert_eq!(get(SEALED), 1);
                assert_eq!(
                    stored() as u16,
                    if replace { image::LAYOUT_CRC } else { crc }
                );
                let next = if new && flags == 255 { 0 } else { flags };
                let [lo, hi] = (stored() as u16).to_le_bytes();
                for (i, byte) in [next, if new { 1 } else { version }, lo, hi]
                    .into_iter()
                    .enumerate()
                {
                    assert_eq!(get(HEADER + i), byte);
                    assert_eq!(get(IMAGE + i), byte);
                }
                assert_eq!(get(IMAGE + 4), 0x5a);
                let layer = next & 127;
                let moved = ok && (replace || crc == image::LAYOUT_CRC) && layer < 126;
                assert_eq!(get(MOVED), if moved { layer } else { 255 });
                let usable = layer < if next & 128 == 0 { 12 } else { 10 } || layer >= 126;
                let result = image::seal(&mut pages);
                assert_eq!(
                    result.is_ok(),
                    ok && (replace || crc == image::LAYOUT_CRC) && usable
                );
                if result.is_ok() {
                    accepted += 1;
                    serial::queries(&mut pages, replace);
                    for i in 0..4 {
                        assert_eq!(get(IMAGE + i), pages[i]);
                    }
                } else {
                    assert_eq!(pages[..4], input);
                    if moved {
                        blocked_moves += 1;
                    }
                }
            }
        }
    }
    serial::edits(&mut pages);
    serial::tables(&mut pages);
    word(0x3f640, original[0] as u32);
    word(0x3f644, original[1] as u32);
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    serial::timed(&pages);
    serial::restore(saved);
    print(b"seal matched 624 serial replies\n\0");
    assert_eq!(regular(1), 0);
    assert_eq!(append(1), 0);
    assert_eq!(half(NEXT) as usize, USED);
    assert_eq!(accepted, 104);
    assert_eq!(blocked_moves, 920);
    print(b"seal matched 196608 header cases\n\0");
}
