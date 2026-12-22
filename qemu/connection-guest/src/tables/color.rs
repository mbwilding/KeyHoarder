use super::*;
use dygma_protocol::{MAX_PAYLOAD, Side};
use dygma_split_link::half_lighting::HalfLighting;
use keyboard_engine::lighting::{Lighting, Update};

const CPACR: usize = 0xe000ed88;
const FPU_ACCESS: u32 = 0xf << 20;
const FRAMES: usize = 0x2003e000;
const COUNT: usize = FRAMES + 40 * 32;

extern "C" fn left() -> u32 {
    1
}
extern "C" fn right() -> u32 {
    2
}

extern "C" fn capture(_: usize, packet: crate::Packet) -> u32 {
    let n = get(COUNT);
    assert!(n < 40);
    assert_eq!((get(COMMIT), get(REFRESH)), (1, 0));
    for (i, v) in packet.0.into_iter().enumerate() {
        word(FRAMES + n as usize * 32 + 4 * i, v);
    }
    put(COUNT, n + 1);
    1
}

fn verify(palette: bool) {
    let mut state = Lighting::default();
    if palette {
        for (i, b) in state.palette.iter_mut().enumerate() {
            *b = field::<2>(EXPECTED, i) as u8;
        }
    } else {
        for i in 0..keyboard_engine::geometry::COLORS {
            let index = field::<2>(EXPECTED, i) as u8;
            state.colors.write(i, &[index]).unwrap();
        }
    }
    assert_eq!(get(COUNT), if palette { 3 } else { 40 });
    for n in 0..get(COUNT) {
        let at = FRAMES + usize::from(n) * 32;
        let side = if n < 20 { Side::Left } else { Side::Right };
        let update = if palette {
            Update::Palette(n)
        } else if n % 20 < 10 {
            Update::Keys(n % 10)
        } else {
            Update::Underglow(n % 10)
        };
        let mut bytes = [0; MAX_PAYLOAD];
        let packet = state
            .packet(side, update, true, true, false, &mut bytes)
            .unwrap();
        assert_eq!(get(at), packet.command);
        assert_eq!(
            get(at + 1),
            if palette {
                0
            } else if n < 20 {
                1
            } else {
                2
            }
        );
        let length = usize::from(get(at + 2) & 127);
        assert_eq!(length + usize::from(palette), packet.payload.len());
        for (i, &byte) in packet.payload.iter().enumerate() {
            let mask = if !palette && i + 1 == length { 15 } else { 255 };
            if get(at + 4 + i) & mask != byte {
                fail(b"color frame\0");
            }
        }
    }
}

const PALETTE: usize = 3501;
const COLORS: usize = 3565;
const END: usize = 4455;
const REFRESH: usize = SPACE + 4;

extern "C" fn refresh() {
    assert_eq!(get(COMMIT), 1);
    put(REFRESH, get(REFRESH) + 1);
}

fn compare(palette: bool) {
    let (entry, cmd, count, width) = if palette {
        (0x407ddusize, c"palette", 64, 4)
    } else {
        (0x3fea9usize, c"colormap.map", 1780, 2)
    };
    let stock: extern "C" fn(usize, *const u8) -> u32 = unsafe { core::mem::transmute(entry) };
    for i in 0..2 * count {
        put(EXPECTED + i, 0);
    }
    for len in (width..=count).rev().step_by(width) {
        for i in 0..len {
            let v = if palette {
                (len + i * 17) as u8
            } else {
                ((i * 7 + len / 2) % 16) as u8
            };
            for at in [INPUT, EXPECTED] {
                put(at + 2 * i, 0);
                put(at + 2 * i + 1, v);
            }
        }
        put(COUNT, 0);
        put(COMMIT, 0);
        put(REFRESH, 0);
        word(INDEX, 0);
        word(LENGTH, len as u32);
        stock(0, cmd.as_ptr().cast());
        assert_eq!(read(INDEX), len);
        assert_eq!((get(COMMIT), get(REFRESH)), (1, 1));
        word(OUTPUT, 0);
        put(SPACE, 0);
        stock(0, cmd.as_ptr().cast());
        assert_eq!(read(OUTPUT), count);
        verify(palette);
    }
}

pub(super) fn exercise() {
    redirect(0x44054, left as *const ());
    redirect(0x44068, right as *const ());
    redirect(0x4b9ac, capture as *const ());
    redirect(0x49098, refresh as *const ());
    redirect(0x404ec, eol as *const ());
    redirect(0x3f940, eol as *const ());
    redirect(0x3d618, number::<2> as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    initialise();
    for i in PALETTE..END {
        put(IMAGE + i, 0);
    }
    compare(true);
    print(b"color matched 16 palette prefixes\n\0");
    compare(false);
    print(b"color matched 890 packed prefixes\n\0");
}

pub(super) fn initialise() {
    word(CPACR, FPU_ACCESS);
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    put(0x2000ce0e, 10);
    for (at, base) in [(0x2000ce56, PALETTE), (0x2000ce10, COLORS)] {
        for (i, b) in (base as u16).to_le_bytes().into_iter().enumerate() {
            put(at + i, b);
        }
    }
}
