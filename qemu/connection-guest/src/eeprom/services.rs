use super::{STATE, fail, get, put, redirect, resume};

const OPTIONS: usize = STATE + 8;
const NEXT: usize = STATE + 9;
const BUSY: usize = STATE + 10;
const WAITS: usize = STATE + 11;
const ERASE_BUSY: usize = STATE + 12;
const WRITE_BUSY: usize = STATE + 13;
const YIELDS: usize = STATE + 16;

#[repr(u8)]
enum Service {
    Cdc,
    Connected,
    Raw,
    Hid,
    Report,
    Usb,
    Initialised,
    Wireless,
    Ble,
}
use Service::*;

fn expect(service: Service) {
    if get(NEXT) != service as u8 {
        fail(b"EEPROM yield order\0")
    }
}

fn advance(current: Service, next: Service) {
    expect(current);
    put(NEXT, next as u8);
}

fn branch(current: Service, mask: u8, yes: Service, no: Service) -> u32 {
    let result = get(OPTIONS) & mask != 0;
    advance(current, if result { yes } else { no });
    result as u32
}

extern "C" fn cdc() {
    advance(Cdc, Connected);
    let count = unsafe { core::ptr::read_volatile(YIELDS as *const u32) };
    super::word(YIELDS, count + 1);
    if get(BUSY) != 0 {
        put(BUSY, 0);
        put(WAITS, get(WAITS) + 1);
    } else {
        resume();
    }
}
extern "C" fn connected() -> u32 {
    branch(Connected, 1, Raw, Hid)
}
extern "C" fn raw() {
    advance(Raw, Hid);
}
extern "C" fn hid() {
    advance(Hid, Report);
}
extern "C" fn report() {
    advance(Report, Usb);
}
extern "C" fn usb() {
    advance(Usb, Initialised);
}
extern "C" fn initialised() -> u32 {
    branch(Initialised, 2, Wireless, Cdc)
}
extern "C" fn wireless() -> u32 {
    branch(Wireless, 4, Ble, Cdc)
}
extern "C" fn ble() {
    advance(Ble, Cdc);
}

extern "C" fn busy(store: usize) -> u32 {
    expect(Cdc);
    assert_eq!(store, 0);
    assert_eq!(get(BUSY), 0);
    let counter = match get(STATE) {
        0 => ERASE_BUSY,
        1 => WRITE_BUSY,
        _ => fail(b"EEPROM busy order\0"),
    };
    if get(counter) == 0 {
        return 0;
    }
    put(counter, get(counter) - 1);
    put(BUSY, 1);
    1
}

pub(super) fn run(test: impl FnOnce()) {
    let hooks = [
        (0x423b0, super::metadata::connection as *const ()),
        (0x425c0, super::metadata::name as *const ()),
        (0x3d16c, super::no as *const ()),
        (0x3f446, super::address as *const ()),
        (0x3a594, super::erase as *const ()),
        (0x3a414, super::write as *const ()),
        (0x3a6a0, busy as *const ()),
        (0x3d7b2, cdc as *const ()),
        (0x3234c, connected as *const ()),
        (0x4c5a4, raw as *const ()),
        (0x4c8a4, hid as *const ()),
        (0x4c7dc, report as *const ()),
        (0x3d7a8, usb as *const ()),
        (0x32358, initialised as *const ()),
        (0x3f008, wireless as *const ()),
        (0x3211c, ble as *const ()),
    ];
    let original = hooks.map(|(at, _)| core::array::from_fn::<_, 10, _>(|i| get(at + i)));
    for (at, target) in hooks {
        redirect(at, target);
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    super::word(YIELDS, 0);
    test();

    for ((at, _), bytes) in hooks.into_iter().zip(original) {
        for (i, byte) in bytes.into_iter().enumerate() {
            put(at + i, byte);
        }
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
}

pub(super) fn configure(case: u8) {
    put(OPTIONS, case);
    put(NEXT, Cdc as u8);
}

pub(super) fn prepare() {
    put(ERASE_BUSY, (get(OPTIONS) >> 3) & 3);
    put(WRITE_BUSY, (get(OPTIONS) >> 5) & 3);
    put(WAITS, 0);
}

pub(super) fn check(requested: bool) {
    expect(Cdc);
    assert_eq!(get(BUSY), 0);
    let options = get(OPTIONS);
    let waits = if requested {
        ((options >> 3) & 3) + ((options >> 5) & 3)
    } else {
        0
    };
    assert_eq!(get(WAITS), waits);
}

pub(super) fn yields() -> u32 {
    unsafe { core::ptr::read_volatile(YIELDS as *const u32) }
}
