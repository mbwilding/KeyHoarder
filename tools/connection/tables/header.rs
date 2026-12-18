use super::*;

const HEADER: usize = 0x20011dc2;
const LAYERS: usize = 0x20009b06;
const MOVED: usize = SPACE + 12;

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
        assert_eq!(rust.push(b'\n'), Some(&b"\r\n.\r\n"[..]));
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
