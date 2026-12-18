use super::*;
use defy_core::keyboard::Keyboard;

const COUNT: usize = 0x20009bbf;
const STATE: usize = 0x20010644;
const ORDER: usize = 0x20010648;
const LIVE: usize = 0x200106b7;

fn compare(keyboard: &Keyboard) {
    let refresh: extern "C" fn(u32) = unsafe { core::mem::transmute(0x44691usize) };
    for (i, code) in keyboard.replay_keymap().into_iter().enumerate() {
        refresh(i as u32);
        let at = LIVE + i * 2;
        if u16::from_le_bytes([get(at), get(at + 1)]) != code {
            crate::number(read(STATE) as u32);
            crate::number(i as u32);
            fail(b"layout lookup\0");
        }
    }
}

pub(super) fn exercise() {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x48025usize) };
    let mut pages = [0xff; image::SIZE];
    image::save(&mut Focus::default(), &mut pages).unwrap();
    let mut custom = [0u16; KEYS];
    for (i, code) in custom.iter_mut().enumerate() {
        *code = match (i + i / 80) % 8 {
            0 => 0,
            1 => 0x48e9,
            2 => 0x104,
            3 => 4 + i as u16 % 22,
            _ => 65535,
        };
        for (k, b) in code.to_be_bytes().into_iter().enumerate() {
            pages[KEYMAP + 2 * i + k] = b;
            put(IMAGE + KEYMAP + 2 * i + k, b);
        }
    }
    for i in 0..4 {
        put(0x20011dc2 + i, pages[i]);
        put(IMAGE + i, pages[i]);
    }
    let mut rust = image::restore(&pages).unwrap();
    let mut keyboard = Keyboard::default();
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
        rust.apply_keyboard(&mut keyboard);
        feed(&mut rust, b"keymap.default");
        expect(&mut rust, 160);
        focus(0, c"keymap.default".as_ptr().cast());
        assert_eq!(read(OUTPUT), 160);
        for i in 0..160 {
            let at = 0x502ad + i * 2;
            assert_eq!(
                field::<2>(EXPECTED, i) as u16,
                u16::from_le_bytes([get(at), get(at + 1)])
            );
        }
        let limit = if only == 0 { 12 } else { 10 };
        for descending in [false, true] {
            for mask in 0..1u32 << limit {
                select(&mut keyboard, limit, mask, descending);
                compare(&keyboard);
            }
        }
        for descending in [false, true] {
            for mask in 1..1024 {
                select(&mut keyboard, 10, mask, descending);
                toggle(&mut rust, &mut keyboard, 1 - only);
                compare(&keyboard);
                toggle(&mut rust, &mut keyboard, only);
                compare(&keyboard);
                assert_eq!(keyboard.active_layers(), mask);
            }
        }
        for a in 0..limit {
            for b in 0..limit {
                if a == b {
                    continue;
                }
                let mask = (1 << a) | (1 << b);
                select(&mut keyboard, limit, mask, a > b);
                for phase in [a, b] {
                    feed(&mut rust, b"keymap.custom");
                    for i in 0..KEYS {
                        let value = match (i + i / 80 + phase) % 5 {
                            0 => 0,
                            1 => 4 + (i % 22) as u16,
                            2 => 0x104,
                            _ => u16::MAX,
                        };
                        arg(&mut rust, i, value);
                    }
                    assert_eq!(rust.push(b'\n'), Some(&b"\r\n.\r\n"[..]));
                    word(INDEX, 0);
                    word(LENGTH, KEYS as u32);
                    put(COMMIT, 0);
                    focus(0, c"keymap.custom".as_ptr().cast());
                    assert_eq!(get(COMMIT), 1);
                    rust.apply_keyboard(&mut keyboard);
                    compare(&keyboard);
                }
                image::save(&mut rust, &mut pages).unwrap();
                cold(&pages, limit, mask, a > b);
                select(&mut keyboard, limit, mask, a > b);
                compare(&keyboard);
            }
        }
    }
    print(b"layout matched 8184 live mode switches\n\0");
    print(b"layout matched 222 double edits and cold rebuilds\n\0");
    print(b"layout matched 160 factory words and 10240 layer stacks\n\0");
}

fn select(keyboard: &mut Keyboard, limit: usize, mask: u32, descending: bool) {
    let recompute: extern "C" fn() = unsafe { core::mem::transmute(0x446c1usize) };
    keyboard.set_active_layers(0);
    word(STATE, mask);
    let mut active = 0;
    let mut used = 0;
    for i in 0..limit {
        let layer = if descending { limit - 1 - i } else { i };
        if mask & (1 << layer) != 0 {
            put(ORDER + used, layer as u8);
            used += 1;
            active |= 1 << layer;
            keyboard.set_active_layers(active);
        }
    }
    put(COUNT, used as u8);
    recompute();
}
#[inline(never)]
fn cold(pages: &[u8; image::SIZE], limit: usize, mask: u32, descending: bool) {
    let mut rust = image::restore(pages).unwrap();
    let mut keyboard = Keyboard::default();
    rust.apply_keyboard(&mut keyboard);
    select(&mut keyboard, limit, mask, descending);
    compare(&keyboard);
}

fn toggle(rust: &mut Focus, keyboard: &mut Keyboard, only: u16) {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x48025usize) };
    feed(rust, b"keymap.onlyCustom");
    arg(rust, 0, only);
    assert_eq!(rust.push(b'\n'), Some(&b"\r\n.\r\n"[..]));
    word(INDEX, 0);
    word(LENGTH, 1);
    put(COMMIT, 0);
    focus(0, c"keymap.onlyCustom".as_ptr().cast());
    assert_eq!(get(COMMIT), 1);
    assert_eq!(get(IMAGE) >> 7, only as u8);
    rust.apply_keyboard(keyboard);
}
