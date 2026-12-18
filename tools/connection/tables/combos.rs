use super::*;
const BASE: usize = 6522;
pub(super) const MANAGER: usize = 0x2003a000;
const CONFIG: usize = MANAGER + 75;
fn compare(
    rust: &mut Focus,
    pages: &mut [u8; image::SIZE],
    cmd: &core::ffi::CStr,
    values: impl Iterator<Item = u16>,
) {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x45b31usize) };
    feed(rust, cmd.to_bytes());
    let mut len = 0;
    for v in values {
        arg(rust, len, v);
        len += 1;
    }
    ack(rust);
    image::save(rust, pages).unwrap();
    word(INDEX, 0);
    word(LENGTH, len as u32);
    put(COMMIT, 0);
    focus(MANAGER, cmd.as_ptr().cast());
    let map = cmd == c"combos.map";
    assert_eq!(read(INDEX), len);
    assert_eq!(get(COMMIT), if map { 33 } else { 1 });
    for i in BASE..BASE + 326 {
        if get(IMAGE + i) != pages[i] {
            fail(b"combo storage\0");
        }
    }
    feed(rust, cmd.to_bytes());
    let count = if map { 289 } else { 1 };
    expect(rust, count);
    focus(MANAGER, cmd.as_ptr().cast());
    assert_eq!(read(OUTPUT), count);
}
pub(super) fn exercise() {
    redirect(0x45264, eol as *const ());
    redirect(0x3d618, number::<2> as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    let mut pages = [0xff; image::SIZE];
    let mut rust = Focus::default();
    image::save(&mut rust, &mut pages).unwrap();
    initialise(&pages);
    for len in 1..=289 {
        compare(
            &mut rust,
            &mut pages,
            c"combos.map",
            (0..len).map(|i| match i {
                0 => len as u16,
                _ if i % 9 == 0 => [0, 54114, 54115, 54370, 54371, 65535][(i / 9 + len) % 6],
                _ if i % 9 == 8 => 511,
                _ => (len + i * 53) as u16,
            }),
        );
    }
    for name in [c"combos.window", c"combos.idleTime"] {
        for v in [0, 4, 5, 6, 499, 500, 501, 999, 1000, 1001, 65535] {
            compare(&mut rust, &mut pages, name, core::iter::once(v));
        }
    }
    startup(&mut pages);
    print(b"combos matched 289 uploads and 22 timing edits\n\0");
}

extern "C" fn reserve(bytes: u32) -> u32 {
    assert_eq!(bytes, 326);
    BASE as u32
}

#[inline(never)]
fn startup(pages: &mut [u8; image::SIZE]) {
    let setup: extern "C" fn(usize) = unsafe { core::mem::transmute(0x45da5usize) };
    redirect(0x482e8, reserve as *const ());
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    for version in 0..=255u8 {
        for count in [0, 32, 33, 255] {
            for (window, idle) in [(4u16, 1001u16), (5, 1000), (500, 0), (501, 65535)] {
                pages[BASE..BASE + 2].copy_from_slice(&window.to_le_bytes());
                pages[BASE + 2] = count;
                pages[BASE + 3] = version;
                pages[BASE + 4..BASE + 6].copy_from_slice(&idle.to_le_bytes());
                for i in BASE..BASE + 326 {
                    put(IMAGE + i, pages[i]);
                }
                put(COMMIT, 0);
                setup(MANAGER);
                let expected = image::boot::replay(pages).unwrap();
                for i in 0..326 {
                    assert_eq!(get(IMAGE + BASE + i), expected.buffer[BASE + i]);
                    assert_eq!(get(CONFIG + i), expected.buffer[BASE + i]);
                }
                let repairs = if version != 2 {
                    35
                } else {
                    u8::from(count > 32) + u8::from(idle > 1000)
                };
                assert_eq!(
                    get(COMMIT),
                    repairs + u8::from(!(5..=500).contains(&window))
                );
            }
        }
    }
    print(b"combos matched 4096 stock starts\n\0");
}

pub(super) fn initialise(pages: &[u8; image::SIZE]) {
    for i in 0..326 {
        put(CONFIG + i, pages[BASE + i]);
        put(IMAGE + BASE + i, pages[BASE + i]);
    }
    word(MANAGER + 404, CONFIG as u32);
    for (i, b) in (BASE as u16).to_le_bytes().into_iter().enumerate() {
        put(MANAGER + 402 + i, b);
    }
}
