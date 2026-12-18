use super::*;
const AUTO: usize = 6848;
const CAPS: usize = AUTO + 4;
const OFFSET: usize = 0x2003a480;
const AUTO_MANAGER: usize = 0x20010758;
const CAPS_MANAGER: usize = 0x2001078c;

extern "C" fn reserve(size: u32) -> u32 {
    assert_eq!(size, 4);
    read(OFFSET) as u32
}

fn setup(base: usize) {
    word(OFFSET, base as u32);
    let addr = if base == AUTO { 0x44bd5usize } else { 0x4510d };
    let init: extern "C" fn(usize) = unsafe { core::mem::transmute(addr) };
    init(if base == AUTO {
        AUTO_MANAGER
    } else {
        CAPS_MANAGER
    });
}

fn edit(rust: &mut Focus, pages: &mut [u8; image::SIZE], name: &core::ffi::CStr, v: u16) {
    let (addr, manager) = if name.to_bytes().starts_with(b"auto") {
        (0x44ab1usize, AUTO_MANAGER)
    } else {
        (0x44fe5, CAPS_MANAGER)
    };
    scalar(rust, pages, name, v, addr, manager, AUTO..CAPS + 4);
}

pub(super) fn exercise() {
    redirect(0x44960, eol as *const ());
    redirect(0x44f14, eol as *const ());
    redirect(0x482e8, reserve as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    let mut pages = [0xff; image::SIZE];
    let mut rust = Focus::default();
    image::save(&mut rust, &mut pages).unwrap();
    for i in AUTO..CAPS + 4 {
        put(IMAGE + i, pages[i]);
    }
    for (base, enabled, timeout) in [
        (AUTO, c"autoshift.enabled", c"autoshift.timeout"),
        (CAPS, c"capsword.enabled", c"capsword.timeout"),
    ] {
        setup(base);
        for v in 0..512 {
            edit(&mut rust, &mut pages, enabled, v);
            if base == CAPS {
                edit(&mut rust, &mut pages, c"capsword.continuation", v);
            }
        }
        for v in [0, 49, 50, 51, 1999, 2000, 2001, 29999, 30000, 30001, 65535] {
            edit(&mut rust, &mut pages, timeout, v);
        }
    }
    startup(&mut pages);
    print(b"shift matched 1558 Auto Shift and Caps Word edits\n\0");
}

#[inline(never)]
fn startup(pages: &mut [u8; image::SIZE]) {
    for v in 0..=255u8 {
        for (timeout, idle) in [(49u16, 30001u16), (50, 30000), (2000, 0), (2001, 65535)] {
            pages[AUTO..AUTO + 2].copy_from_slice(&timeout.to_le_bytes());
            pages[AUTO + 2] = v;
            pages[AUTO + 3] = v ^ 0x55;
            pages[CAPS..CAPS + 2].copy_from_slice(&idle.to_le_bytes());
            pages[CAPS + 2] = !v;
            pages[CAPS + 3] = v;
            for i in AUTO..CAPS + 4 {
                put(IMAGE + i, pages[i]);
            }
            put(COMMIT, 0);
            setup(AUTO);
            setup(CAPS);
            let expected = image::boot::replay(pages).unwrap();
            for i in AUTO..CAPS + 4 {
                assert_eq!(get(IMAGE + i), expected.buffer[i]);
            }
            let commits = [
                !(50..=2000).contains(&timeout),
                v > 1,
                idle > 30000,
                (!v) > 1,
                v > 7,
            ];
            assert_eq!(get(COMMIT), commits.into_iter().map(u8::from).sum::<u8>());
        }
    }
    print(b"shift matched 1024 paired starts\n\0");
}

pub(super) fn initialise(caps: bool) {
    crate::with_hooks([(0x482e8, reserve as *const ())], || {
        setup(if caps { CAPS } else { AUTO })
    });
}
