use super::{
    IO, fail, get, print, put,
    radio::{COMMIT, EEPROM, IMAGE, commit, no},
    redirect,
};
use core::ptr::{read_volatile, write_volatile};

const SIZE: usize = 8192;
const START: usize = 1661;
pub(super) const MANAGER: usize = 0x2000fdf0;
pub(super) const RECORDS: usize = MANAGER + 0x5a;
const MASK: usize = IO + 64;
const COUNT: usize = IO + 65;
const IDS: usize = IO + 66;

extern "C" fn allocate(bytes: u32) -> u32 {
    if bytes != 234 {
        fail(b"BLE slice size\0")
    }
    START as u32
}
extern "C" fn led(_: usize, index: u32, on: u32) {
    if index >= 5 || on > 1 {
        fail(b"LED index\0")
    }
    put(MASK, get(MASK) | ((on as u8) << index));
}
extern "C" fn count() -> u32 {
    get(COUNT) as u32
}
extern "C" fn list(ids: *mut u16, len: *mut u32) -> u32 {
    if unsafe { read_volatile(len) } != count() {
        fail(b"peer count\0")
    }
    for i in 0..count() as usize {
        unsafe { write_volatile(ids.add(i), read_volatile((IDS + 2 * i) as *const u16)) }
    }
    0
}

pub(super) fn install() {
    for (at, target) in [
        (0x482b0, allocate as *const ()),
        (0x3f640, commit as *const ()),
        (0x4230c, no as *const ()),
        (0x427b4, led as *const ()),
        (0x402fc, no as *const ()),
        (0x40314, no as *const ()),
        (0x3d16c, no as *const ()),
        (0x3db5e, no as *const ()),
        (0x31f74, no as *const ()),
        (0x31ef4, no as *const ()),
        (0x375cc, count as *const ()),
        (0x37604, list as *const ()),
    ] {
        redirect(at, target);
    }
    super::word(EEPROM, IMAGE as u32);
    super::word(EEPROM + 4, SIZE as u32);
    unsafe { core::arch::asm!("dsb", "isb") };
    let setup: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x427e1usize) };
    for _ in 0..2 {
        put(MASK, 0);
        for i in START..START + 234 {
            put(IMAGE + i, 0xff);
        }
        if setup(MANAGER) != 0 {
            fail(b"BLE startup\0")
        }
    }
}

pub fn seed(force: bool) {
    put(COUNT, 5);
    for i in 0..5 {
        let id = (i + 1) as u16;
        unsafe { write_volatile((IDS + 2 * i) as *mut u16, id) };
        for (j, byte) in id.to_le_bytes().into_iter().enumerate() {
            put(IMAGE + START + 40 * i + j, byte);
            put(RECORDS + 40 * i + j, byte);
        }
    }
    put(super::FORCE, force as u8);
    put(IMAGE + 1894, force as u8);
}

pub fn pairing_key() {
    use super::{ACTION, connection::Signals};
    redirect(0x31f10, no as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    let handler: extern "C" fn(usize, *mut u16, u32, u32) -> u32 =
        unsafe { core::mem::transmute(0x42c75usize) };
    let mut requests = 0;
    for mask in 0..8 {
        let s = Signals {
            wireless_board: mask & 4 != 0,
            connectors: [mask & 1 != 0, mask & 2 != 0],
            ..Signals::default()
        };
        put(IO + 2, s.connectors[0] as u8);
        put(IO + 3, s.connectors[1] as u8);
        put(IO + 4, 0);
        put(IO + 8, 0);
        put(IO + 10, s.wireless_board as u8);
        for code in [0xd35c, 0xd35d, 0xd35e] {
            for state in 0..=u8::MAX {
                seed(false);
                put(MANAGER + 1, 0);
                put(MANAGER + 0x14a, 0);
                put(ACTION, 0);
                put(COMMIT, 0);
                let mut key = code;
                handler(MANAGER, &mut key, 0x34, u32::from(state));
                let expected = s.requests_ble_restart(code, state) as u8;
                if get(ACTION) != 3 * expected
                    || get(COMMIT) != expected
                    || get(MANAGER + 1) != expected
                    || get(super::FORCE) != expected
                    || get(IMAGE + 1894) != expected
                {
                    fail(b"pairing key\0")
                }
                requests += u32::from(expected);
            }
        }
    }
    if requests != 192 {
        fail(b"pairing request count\0")
    }
    print(b"peers passed 6144 pairing key cases and 192 simulated reset requests\n\0");
}
