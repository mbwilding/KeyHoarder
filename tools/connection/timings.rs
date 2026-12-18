use super::{
    IO, fail, get, ignore, print, put,
    radio::{COMMIT, EEPROM, IMAGE, commit},
    redirect, word,
};

const MOUSE: usize = 1649;
const QUKEYS: usize = 4455;
pub(super) const INSTANCE: usize = IO + 4608;
const MOUSE_CACHE: [usize; 10] = [
    0x20009bd3, 0x20009bce, 0x20009bcf, 0x20009bcc, 0x20009bca, 0x20009bcb, 0x20009bd2, 0x20009bd0,
    0x20009bd1, 0x20009bd4,
];
const QUKEY_CACHE: [usize; 5] = [
    INSTANCE + 36,
    INSTANCE + 37,
    INSTANCE + 35,
    INSTANCE + 38,
    INSTANCE + 39,
];

extern "C" fn allocate(size: u32) -> u32 {
    match size {
        10 => MOUSE as u32,
        5 => QUKEYS as u32,
        _ => fail(b"timing allocation\0"),
    }
}

fn set<const N: usize>(addresses: [usize; N], values: [u8; N]) {
    for (address, value) in addresses.into_iter().zip(values) {
        put(address, value);
    }
}

fn check<const N: usize>(addresses: [usize; N], values: [u8; N], message: &'static [u8]) {
    for (address, value) in addresses.into_iter().zip(values) {
        if get(address) != value {
            fail(message);
        }
    }
}

pub fn exercise() {
    let mouse: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x49cb5usize) };
    let qukeys: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x4ae79usize) };
    redirect(0x4c49c, ignore as *const ());
    redirect(0x482b0, allocate as *const ());
    redirect(0x3f640, commit as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    word(EEPROM, IMAGE as u32);
    word(EEPROM + 4, 8192);
    let mouse_bytes = core::array::from_fn(|i| IMAGE + MOUSE + i);
    let qukey_bytes = core::array::from_fn(|i| IMAGE + QUKEYS + i);
    let mouse_defaults = [1, 1, 0, 1, 64, 0, 1, 50, 0, 127];
    let qukey_defaults = [250, 0, 80, 50, 75];
    for input in 0..=u16::MAX {
        let [lo, hi] = input.to_le_bytes();
        let mut m = [lo, lo, hi, hi, lo, hi, !hi, lo, hi, !lo];
        let mut q = [lo, hi, lo, hi, !lo];
        set(mouse_bytes, m);
        set(qukey_bytes, q);
        for _ in 0..2 {
            set(MOUSE_CACHE, mouse_defaults);
            set(QUKEY_CACHE, qukey_defaults);
            put(COMMIT, 0);
            put(EEPROM + 9, 0);
            if mouse(0) != 0 || qukeys(INSTANCE) != 0 {
                fail(b"timing setup\0");
            }
            let prior = (m, q);
            let mut cached_m = m;
            let mut cached_q = q;
            for i in [0, 3, 6, 9] {
                if prior.0[if i == 9 { 0 } else { i }] == 255 {
                    m[i] = mouse_defaults[i];
                    cached_m[i] = m[i];
                }
            }
            for i in [1, 4, 7] {
                if m[i..i + 2] == [255, 255] {
                    m[i] = mouse_defaults[i];
                    cached_m[i] = m[i];
                    cached_m[i + 1] = 0;
                }
            }
            if u16::from_le_bytes([q[0], q[1]]) > 60000 {
                q[0] = 250;
                cached_q[0] = 250;
                cached_q[1] = 0;
            }
            for i in [2, 3, 4] {
                if q[i] > if i == 2 { 100 } else { 254 } {
                    q[i] = qukey_defaults[i];
                    cached_q[i] = q[i];
                }
            }
            check(MOUSE_CACHE, cached_m, b"mouse cache\0");
            check(QUKEY_CACHE, cached_q, b"qukey cache\0");
            check(mouse_bytes, m, b"mouse buffer\0");
            check(qukey_bytes, q, b"qukey buffer\0");
            if get(COMMIT) != 0 || get(EEPROM + 9) != u8::from(prior != (m, q)) {
                fail(b"timing commit or dirty flag\0");
            }
        }
    }
    print(b"timings matched 131072 paired mouse and Qukey starts\n\0");
    setters()
}

const ARGUMENTS: usize = INSTANCE + 64;
const COUNT: usize = ARGUMENTS + 12;
const NEXT: usize = COUNT + 1;

extern "C" fn eol() -> u32 {
    u32::from(get(NEXT) == get(COUNT))
}

extern "C" fn parse() -> u32 {
    let index = get(NEXT);
    if index >= get(COUNT) {
        fail(b"timing argument\0");
    }
    put(NEXT, index + 1);
    unsafe { core::ptr::read_volatile((ARGUMENTS + 4 * index as usize) as *const u32) }
}

fn setters() {
    type Focus = extern "C" fn(usize, *const u8) -> u32;
    let mouse: Focus = unsafe { core::mem::transmute(0x499c1usize) };
    let qukeys: Focus = unsafe { core::mem::transmute(0x4acadusize) };
    redirect(0x496dc, eol as *const ());
    redirect(0x4a6fc, eol as *const ());
    redirect(0x3d6d4, parse as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    for (call, name, offset, cache) in [
        (mouse, c"mouse.speedDelay", MOUSE + 1, MOUSE_CACHE[1]),
        (mouse, c"mouse.accelDelay", MOUSE + 4, MOUSE_CACHE[4]),
        (mouse, c"mouse.wheelDelay", MOUSE + 7, MOUSE_CACHE[7]),
        (qukeys, c"qukeys.holdTimeout", QUKEYS, QUKEY_CACHE[0]),
    ] {
        for value in 0..=u16::MAX {
            let [lo, hi] = value.to_le_bytes();
            for count in 1..=3 {
                let expected = [lo, if count == 1 { 0 } else { hi }];
                word(ARGUMENTS, if count == 2 { lo.into() } else { value.into() });
                word(
                    ARGUMENTS + 4,
                    if count == 2 {
                        u32::from(hi)
                    } else {
                        u32::from(!hi)
                    },
                );
                word(ARGUMENTS + 8, 256 + u32::from(hi));
                put(COUNT, count);
                put(NEXT, 0);
                put(COMMIT, 0);
                put(EEPROM + 9, 0);
                let previous = if value & 1 == 0 { expected } else { [!lo, !hi] };
                let data = [IMAGE + offset, IMAGE + offset + 1];
                set(data, previous);
                set([cache, cache + 1], [!lo, !expected[1]]);
                call(INSTANCE, name.as_ptr().cast());
                check(data, expected, b"timing stored word\0");
                check([cache, cache + 1], expected, b"timing live word\0");
                if get(NEXT) != count
                    || get(COMMIT) != 1
                    || get(EEPROM + 9) != u8::from(previous != expected)
                {
                    fail(b"timing setter effects\0");
                }
            }
        }
    }
    byte_setters(mouse, qukeys);
    superkeys();
    redirect(0x3d6d4, super::radio::number as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    print(b"timings matched 786432 Focus writes\n\0")
}

const BASE: usize = 4460;
const CONFIG: usize = 0x200109bc;
const ACTIVE: usize = 0x200113a8;
fn superkeys() {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x46a99usize) };
    redirect(0x464d8, eol as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    word(0x200109cc, BASE as u32);
    let cache = core::array::from_fn(|i| CONFIG + i);
    let saved = core::array::from_fn(|i| IMAGE + BASE + i);
    let active = core::array::from_fn(|i| ACTIVE + i);
    for (name, offset, guard) in [
        (c"superkeys.waitfor", 6, false),
        (c"superkeys.waitfor", 6, true),
        (c"superkeys.holdstart", 8, false),
        (c"superkeys.repeat", 10, false),
        (c"superkeys.overlap", 11, false),
        (c"superkeys.timeout", 12, false),
    ] {
        for value in 0..=u16::MAX {
            let [a, b] = if guard { 2000u16 } else { 1999u16 }.to_le_bytes();
            let before = [1, 2, 3, 4, 5, 6, a, b, 17, 18, 19, 20, 21, 22];
            let mut expected = before;
            let reset = offset == 8 && value == u16::MAX;
            let [low, high] = value.to_le_bytes();
            if reset {
                expected[4..].copy_from_slice(&[0, 0, 244, 1, 236, 0, 20, 80, 144, 0]);
            } else if !guard {
                expected[offset] = low;
                if !matches!(offset, 10 | 11) {
                    expected[offset + 1] = high;
                }
            }
            set(cache, before);
            set(saved, before);
            set(active, [17, 18, 21, 22, 20]);
            word(ARGUMENTS, value.into());
            put(NEXT, 0);
            put(COUNT, 1);
            put(EEPROM + 9, 0);
            put(COMMIT, 0);
            focus(INSTANCE, name.as_ptr().cast());
            check(cache, expected, b"superkey cache\0");
            check(saved, expected, b"superkey saved\0");
            check(
                active,
                [
                    expected[8],
                    expected[9],
                    expected[12],
                    expected[13],
                    expected[11],
                ],
                b"superkey active\0",
            );
            if get(NEXT) != 1
                || get(COMMIT) != u8::from(!guard) + u8::from(reset)
                || get(EEPROM + 9) != u8::from(before != expected)
            {
                fail(b"superkey setter effects\0");
            }
        }
    }
    print(b"timings matched 393216 Superkey writes\n\0");
}

fn byte_setters(
    mouse: extern "C" fn(usize, *const u8) -> u32,
    qukeys: extern "C" fn(usize, *const u8) -> u32,
) {
    word(0x200109cc, BASE as u32);
    let stored = core::array::from_fn(|i| IMAGE + BASE + i);
    let roles = core::array::from_fn(|i| CONFIG + i);
    for (call, name, offset, cache) in [
        (mouse, c"mouse.speed", MOUSE, MOUSE_CACHE[0]),
        (mouse, c"mouse.accelSpeed", MOUSE + 3, MOUSE_CACHE[3]),
        (mouse, c"mouse.wheelSpeed", MOUSE + 6, MOUSE_CACHE[6]),
        (mouse, c"mouse.speedLimit", MOUSE + 9, MOUSE_CACHE[9]),
        (
            qukeys,
            c"qukeys.overlapThreshold",
            QUKEYS + 2,
            QUKEY_CACHE[2],
        ),
        (
            qukeys,
            c"qukeys.minimumHoldTime",
            QUKEYS + 3,
            QUKEY_CACHE[3],
        ),
        (
            qukeys,
            c"qukeys.minimumPriorInterval",
            QUKEYS + 4,
            QUKEY_CACHE[4],
        ),
    ] {
        for value in 0..=u16::MAX {
            let raw = value as u8;
            let changed = value & 256 != 0;
            word(ARGUMENTS, value.into());
            put(COUNT, 1);
            put(NEXT, 0);
            put(COMMIT, 0);
            put(EEPROM + 9, 0);
            let overlap = if value & 512 == 0 { raw } else { !raw };
            let coupled = offset == QUKEYS + 3;
            let mut expected = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, overlap, 13, 14];
            set(stored, expected);
            set(roles, expected);
            put(ACTIVE + 4, overlap);
            if coupled {
                expected[11] = raw;
            }
            put(cache, !raw);
            put(IMAGE + offset, if changed { !raw } else { raw });
            call(INSTANCE, name.as_ptr().cast());
            check(roles, expected, b"minimum hold cache\0");
            check(stored, expected, b"minimum hold snapshot\0");
            if get(ACTIVE + 4) != expected[11]
                || get(IMAGE + offset) != raw
                || get(cache) != raw
                || get(NEXT) != 1
                || get(COMMIT) != 1 + u8::from(coupled)
                || get(EEPROM + 9) != u8::from(changed || (coupled && raw != overlap))
            {
                fail(name.to_bytes_with_nul());
            }
        }
    }
    print(b"timings matched 458752 mouse and Qukey byte edits\n\0");
}

pub(super) fn initialise_serial(pages: &[u8; 8192]) {
    let hooks = [
        (0x482b0, allocate as *const ()),
        (0x4c49c, ignore as *const ()),
    ];
    let saved = hooks.map(|(at, _)| core::array::from_fn::<_, 8, _>(|i| get(at + i)));
    for (at, hook) in hooks {
        redirect(at, hook);
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    for entry in [0x49cb5usize, 0x4ae79] {
        let setup: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(entry) };
        assert_eq!(setup(INSTANCE), 0);
    }
    for ((at, _), bytes) in hooks.into_iter().zip(saved) {
        for (i, b) in bytes.into_iter().enumerate() {
            put(at + i, b);
        }
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    word(0x200109cc, BASE as u32);
    for i in 0..14 {
        put(CONFIG + i, pages[BASE + i]);
    }
    for (i, index) in [8, 9, 12, 13, 11].into_iter().enumerate() {
        put(ACTIVE + i, pages[BASE + index]);
    }
}
