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
    print(b"hardware matched both version replies and 65536 scan intervals\n\0");
    startup()
}

const BATTERY: usize = 1659;
const SAVING: usize = 0x2000fde6;
const BRIGHT: usize = 0x2000ff7a;
const ALLOC: usize = COUNT + 2;

extern "C" fn allocate(bytes: u32) -> u32 {
    let n = get(ALLOC);
    put(ALLOC, n + 1);
    match (n, bytes) {
        (0, 1) => BATTERY as u32,
        (1, 1) => OFFSET as u32,
        (2, 5) => (OFFSET + 1) as u32,
        _ => fail(b"side allocation\0"),
    }
}

fn startup() {
    let battery: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x42019usize) };
    let hands: extern "C" fn() = unsafe { core::mem::transmute(0x4425dusize) };
    for addr in [0x43640, 0x400fc, 0x3ee12] {
        redirect(addr, super::ignore as *const ());
    }
    redirect(0x482b0, allocate as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    for value in 0..=255u8 {
        for brightness in 0..=255u8 {
            for (flag, stored) in [(0, value), (1, value), (0, !value), (255, !value)] {
                let mut levels = [brightness, 77, 31, 106, flag];
                put(IMAGE + BATTERY, stored);
                put(IMAGE + OFFSET, value);
                for (i, b) in levels.iter().enumerate() {
                    put(IMAGE + OFFSET + 1 + i, *b);
                }
                put(CACHE, 15);
                put(SAVING, 0);
                put(COMMIT, 0);
                put(EEPROM + 9, 0);
                put(ALLOC, 0);
                put(COUNT, 0);
                battery(0);
                hands();
                let erased = stored == 255;
                let reset = value == 255 && brightness == 0;
                let mode = if erased { 0 } else { stored };
                let interval = if reset { 15 } else { value };
                let writes = u8::from(erased) + u8::from(reset) + u8::from(flag != 0);
                if get(SAVING) != mode || get(IMAGE + BATTERY) != mode {
                    fail(b"startup battery\0")
                }
                if get(CACHE) != interval || get(IMAGE + OFFSET) != interval {
                    fail(b"startup interval\0")
                }
                if flag != 0 {
                    levels = [255, 255, 125, 125, 0];
                }
                for (i, b) in levels.iter().enumerate() {
                    if get(BRIGHT + i) != *b || get(IMAGE + OFFSET + 1 + i) != *b {
                        fail(b"startup brightness\0")
                    }
                }
                if get(ALLOC) != 3
                    || get(COMMIT) != writes
                    || get(EEPROM + 9) != u8::from(writes != 0)
                    || get(COUNT) != 0
                {
                    fail(b"startup side effects\0")
                }
            }
        }
    }
    print(b"hardware matched 262144 battery, interval and brightness starts\n\0")
}
