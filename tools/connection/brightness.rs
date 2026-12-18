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

fn check(seed: u8) {
    // Seed the flags byte of the released handler's next stack frame.
    unsafe {
        core::arch::asm!(
            "sub sp, #72",
            "strb r0, [sp, #26]",
            "add sp, #72",
            "blx r1",
            in("r0") u32::from(seed),in("r1") 0x4409du32,clobber_abi("C")
        )
    };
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
            check(seed);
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
    print(b"brightness matched 8192 payloads with 2048 inherited continuation flags\n\0")
}
