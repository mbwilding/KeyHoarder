use super::{
    IO, Packet, fail, get, print, put,
    radio::{COMMIT, EEPROM, IMAGE, NUMBER, commit, no},
    redirect, word,
};
const CACHE: usize = 0x20009bbd;
const OFFSET: usize = 1895;
const COUNT: usize = IO + 4104;
const VALUE: usize = COUNT + 1;

extern "C" fn zero(v: u32) {
    if v != 0 {
        fail(b"side version value\0")
    }
    put(COUNT, get(COUNT) + 1);
}
extern "C" fn capture(_: usize, packet: Packet) -> u32 {
    if packet.0[0] != 0x1000b || packet.0[1] > 255 || packet.0[2..] != [0; 6] {
        fail(b"interval packet\0")
    }
    put(COUNT, get(COUNT) + 1);
    put(VALUE, packet.0[1] as u8);
    1
}
pub fn exercise() {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x4374dusize) };
    let read: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x44239usize) };
    for (at, entry) in [
        (0x486a0, no as *const ()),
        (0x43736, no as *const ()),
        (0x43716, zero as *const ()),
        (0x4b9ac, capture as *const ()),
        (0x3f640, commit as *const ()),
    ] {
        redirect(at, entry);
    }
    unsafe { core::arch::asm!("dsb", "isb") };
    word(EEPROM, IMAGE as u32);
    word(EEPROM + 4, 8192);
    word(0x2000ff78, OFFSET as u32);
    put(COUNT, 0);
    focus(0, c"hardware.side_ver".as_ptr().cast());
    if get(COUNT) != 2 {
        fail(b"side version count\0")
    }
    for input in 0..=u16::MAX {
        let interval = input as u8;
        let old = if input & 256 == 0 {
            interval
        } else {
            !interval
        };
        word(NUMBER, input.into());
        put(IMAGE + OFFSET, old);
        put(EEPROM + 9, 0);
        put(COMMIT, 0);
        put(COUNT, 0);
        focus(0, c"hardware.keyscanInterval".as_ptr().cast());
        if get(COUNT) != 1 || get(VALUE) != interval {
            fail(b"interval broadcast\0")
        }
        if get(CACHE) != interval
            || read(0) != u32::from(interval)
            || get(IMAGE + OFFSET) != interval
            || get(COMMIT) != 1
            || get(EEPROM + 9) != u8::from(old != interval)
        {
            fail(b"interval cache\0")
        }
    }
    print(b"hardware matched both version replies and 65536 scan intervals\n\0")
}
