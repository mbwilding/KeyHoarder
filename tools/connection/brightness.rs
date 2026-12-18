use super::{IO, Packet, fail, get, ignore, print, put, redirect, word};
use defy_protocol::{MAX_PAYLOAD, Side};
#[allow(dead_code)]
#[path = "../../crates/defy-core/src/lighting.rs"]
mod model;
use model::{Lighting, Update};

const ENABLED: usize = 0x20009bc7;
const OWNER: usize = 0x20009b1c;
const LEVELS: usize = 0x2000ff7a;
const COUNT: usize = IO + 4120;
const MORE: usize = COUNT + 1;
const PAYLOAD: usize = COUNT + 4;

extern "C" fn capture(_: usize, packet: Packet) -> u32 {
    let [command, device, flags, _] = packet.0[0].to_le_bytes();
    if command != 20 || device != 0 || flags & 127 != 4 {
        fail(b"brightness frame\0")
    }
    put(COUNT, get(COUNT) + 1);
    put(MORE, flags & 128);
    word(PAYLOAD, packet.0[1]);
    1
}

#[unsafe(naked)]
extern "C" fn check(seed: u32) {
    // Seed the flags byte of the released handler's next stack frame.
    core::arch::naked_asm!(
        "sub sp, #72",
        "strb r0, [sp, #26]",
        "add sp, #72",
        "movw r1, #0x409d",
        "movt r1, #4",
        "bx r1",
    )
}

pub fn exercise() {
    redirect(0x40d28, ignore as *const ());
    redirect(0x40ca8, ignore as *const ());
    redirect(0x4b9ac, capture as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    word(OWNER, 0);
    let mut state = Lighting::default();
    for n in 0..=255u8 {
        state.brightness = [n, !n];
        state.wireless = [n ^ 0x55, n ^ 0xaa];
        word(LEVELS, u32::from_le_bytes([n, !n, n ^ 0x55, n ^ 0xaa]));
        for bits in 0..32 {
            put(IO + 2, bits & 1);
            put(IO + 3, (bits >> 1) & 1);
            put(IO + 4, (bits >> 2) & 1);
            state.disabled = bits & 8 != 0;
            put(ENABLED, u8::from(!state.disabled));
            put(COUNT, 0);
            let seed = (bits & 16) << 3;
            check(seed.into());
            let mut bytes = [0; MAX_PAYLOAD];
            let expected = state
                .packet(
                    Side::Left,
                    Update::Brightness,
                    bits & 7 == 3,
                    true,
                    false,
                    &mut bytes,
                )
                .unwrap();
            if get(COUNT) != 1
                || expected.payload != core::array::from_fn::<u8, 4, _>(|i| get(PAYLOAD + i))
            {
                fail(b"brightness payload\0")
            }
            if get(MORE) != if state.disabled { 0 } else { seed } {
                fail(b"brightness continuation\0")
            }
        }
    }
    print(b"brightness matched 8192 payloads with 2048 inherited continuation flags\n\0");
    setters()
}

const FADE: usize = 0x20011e1b;
const FADE_FLAG: usize = PAYLOAD + 4;

extern "C" fn fade(_: usize, on: u32) {
    put(FADE_FLAG, on as u8);
}

fn setters() {
    use super::radio::{COMMIT, EEPROM, IMAGE, NUMBER, commit, no, number};
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x49315usize) };
    redirect(0x48f78, no as *const ());
    redirect(0x3d6d4, number as *const ());
    let saved: [u8; 8] = core::array::from_fn(|i| get(0x3fab0 + i));
    redirect(0x3fab0, fade as *const ());
    redirect(0x3f640, commit as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    word(EEPROM, IMAGE as u32);
    word(EEPROM + 4, 8192);
    let brightness = 1896usize;
    let fade_at = 1632usize;
    for (address, offset) in [(0x2000ff76, brightness), (0x20011e22, fade_at)] {
        put(address, offset as u8);
        put(address + 1, (offset >> 8) as u8);
    }
    for (slot, name) in [
        c"led.brightness",
        c"led.brightnessUG",
        c"led.brightness.wireless",
        c"led.brightnessUG.wireless",
        c"led.fade",
    ]
    .into_iter()
    .enumerate()
    {
        for value in 0..=u16::MAX {
            let raw = value as u8;
            let bits = (value >> 8) as u8;
            let enabled = bits & 8 == 0;
            put(ENABLED, u8::from(enabled));
            put(IO + 2, bits & 1);
            put(IO + 3, bits >> 1 & 1);
            put(IO + 4, bits >> 2 & 1);
            let mut expected = [10, 30, 70, 90, 130];
            let old = expected[slot];
            expected[slot] = raw;
            word(LEVELS, u32::from_le_bytes([10, 30, 70, 90]));
            put(LEVELS + 4, 0);
            put(FADE, 130);
            word(IMAGE + brightness, u32::from_le_bytes([10, 30, 70, 90]));
            put(IMAGE + brightness + 4, 0);
            put(IMAGE + fade_at, 130);
            word(NUMBER, value.into());
            put(COMMIT, 0);
            put(EEPROM + 9, 0);
            put(COUNT, 0);
            put(FADE_FLAG, 255);
            focus(0, name.as_ptr().cast());
            for (i, &b) in expected[..4].iter().enumerate() {
                if get(LEVELS + i) != b || get(IMAGE + brightness + i) != b {
                    fail(b"Focus brightness cache\0");
                }
            }
            if get(FADE) != expected[4]
                || get(IMAGE + fade_at) != expected[4]
                || get(IMAGE + brightness + 4) != 0
            {
                fail(b"Focus fade cache\0");
            }
            if get(COMMIT) != 1 || get(EEPROM + 9) != u8::from(raw != old) {
                fail(b"Focus LED commit\0");
            }
            let payload = Lighting::brightness_payload(
                [[expected[0], expected[1]], [expected[2], expected[3]]],
                bits & 7 == 3,
                enabled,
            );
            if slot == 4 {
                if get(COUNT) != 0 || get(FADE_FLAG) != u8::from(raw != 0) {
                    fail(b"Focus fade effect\0");
                }
            } else if get(COUNT) != 1
                || get(FADE_FLAG) != 255
                || payload != core::array::from_fn(|i| get(PAYLOAD + i))
            {
                fail(b"Focus brightness effect\0");
            }
        }
    }
    for (i, b) in saved.into_iter().enumerate() {
        put(0x3fab0 + i, b);
    }
    unsafe { core::arch::asm!("dsb", "isb") };
    print(b"brightness matched 327680 Focus LED writes\n\0");
}
