use super::*;
use keyboard_engine::{keyboard::Keyboard, layout::default_code};
use keyboard_settings::Configuration;

const COUNT: usize = 0x20009bbf;
const STATE: usize = 0x20010644;
const ORDER: usize = 0x20010648;
const LIVE: usize = 0x200106b7;
const HEADER: usize = 0x20011dc2;
const FACTORY_LAYERS: usize = 0x20011dbc;
const SEALED: [u8; 4] = [0, 1, 0xfa, 0x1c];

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

fn install() {
    redirect(0x47e94, eol as *const ());
    redirect(0x3d6d4, parse::<2> as *const ());
    // The adjacent signed and unsigned print entries share one decimal capture.
    unsafe {
        core::ptr::write_volatile(0x3d5fa as *mut u16, 0xe000);
    }
    redirect(0x3d5fe, number::<2> as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    let reserve: extern "C" fn(u32) = unsafe { core::mem::transmute(0x47ee1usize) };
    reserve(10);
    put(FACTORY_LAYERS, 2);
    put(IMAGE + KEYMAP - 1, 0x55);
    put(IMAGE + KEYMAP + 2 * KEYS, 0xaa);
}

fn upload(rust: &mut Configuration, keyboard: &mut Keyboard, keys: &[u16; KEYS]) {
    for (i, key) in keys.iter().enumerate() {
        let [high, low] = key.to_be_bytes();
        put(INPUT + 2 * i, high);
        put(INPUT + 2 * i + 1, low);
    }
    super::compare::<2>(KEYS, &[]);
    rust.model_mut().set_keys(0, keys).unwrap();
    rust.apply_keyboard(keyboard);
}

pub(super) fn exercise() {
    install();
    for i in 0..160 {
        let at = 0x502ad + i * 2;
        if u16::from_le_bytes([get(at), get(at + 1)]) != default_code(i) {
            fail(b"factory word\0");
        }
    }
    let custom: [u16; KEYS] = core::array::from_fn(|i| match (i + i / 80) % 8 {
        0 => 0,
        1 => 0x48e9,
        2 => 0x104,
        3 => 4 + i as u16 % 22,
        _ => 65535,
    });
    for (i, &b) in SEALED.iter().enumerate() {
        put(HEADER + i, b);
        put(IMAGE + i, b);
    }
    for i in 0..2 * KEYS {
        put(IMAGE + KEYMAP + i, 0);
        put(EXPECTED + i, 0);
    }
    let mut rust = Configuration::default();
    let mut keyboard = Keyboard::default();
    upload(&mut rust, &mut keyboard, &custom);
    for only in [0, 1] {
        toggle(&mut rust, &mut keyboard, only);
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
                    let keys = core::array::from_fn(|i| match (i + i / 80 + phase) % 5 {
                        0 => 0,
                        1 => 4 + (i % 22) as u16,
                        2 => 0x104,
                        _ => u16::MAX,
                    });
                    upload(&mut rust, &mut keyboard, &keys);
                    compare(&keyboard);
                }
                cold(&rust, limit, mask, a > b);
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
fn cold(live: &Configuration, limit: usize, mask: u32, descending: bool) {
    let mut rust = Configuration::default();
    let keys: [u16; KEYS] = core::array::from_fn(|i| live.model().key(i).unwrap());
    rust.model_mut().set_keys(0, &keys).unwrap();
    rust.set_only_custom(live.layer_limit() == 10);
    let mut keyboard = Keyboard::default();
    rust.apply_keyboard(&mut keyboard);
    select(&mut keyboard, limit, mask, descending);
    compare(&keyboard);
}

fn toggle(rust: &mut Configuration, keyboard: &mut Keyboard, only: u16) {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x48025usize) };
    put(INPUT, 0);
    put(INPUT + 1, only as u8);
    word(INDEX, 0);
    word(LENGTH, 1);
    put(COMMIT, 0);
    focus(0, c"keymap.onlyCustom".as_ptr().cast());
    assert_eq!(get(COMMIT), 1);
    assert_eq!(get(IMAGE) >> 7, only as u8);
    rust.set_only_custom(only == 1);
    rust.apply_keyboard(keyboard);
}
