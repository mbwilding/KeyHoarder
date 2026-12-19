pub mod flash;
#[cfg(not(feature = "rc-replay"))]
mod software;
pub mod watchdog;
use super::{APP, RF, read, write};
use core::{
    arch::naked_asm,
    ptr::{read_volatile, write_volatile},
};

const MODE: usize = 0x20030000;
const BUTTON: usize = MODE + 0x20;
const PIN: usize = MODE + 0x40;
const WINDOW: usize = MODE + 0x48;
const DEBOUNCE: usize = MODE + 0x50;
const RECORD: usize = 0x20007afc;
const PAGE: usize = 0x7f000;
const RTC: usize = 0x220000;
const GPIO: usize = 0x200000;

fn patch(at: usize, old: u16, new: u16) {
    let p = at as *mut u16;
    unsafe {
        assert_eq!(read_volatile(p), old);
        write_volatile(p, new);
    }
}

#[unsafe(naked)]
unsafe extern "C" fn poll(mode: usize, record: usize) -> u32 {
    naked_asm!(
        "push {{r5-r7,lr}}",
        "mov r5,r0",
        "mov r6,r1",
        "ldr pc, =0x7bbcf"
    )
}

fn step(tick: u32, pressed: bool) -> bool {
    write(RTC + 0x504, tick);
    write(GPIO + 0x510, if pressed { 0 } else { 1 << 18 });
    unsafe { poll(MODE, RECORD) != 0 }
}

fn setup() {
    for addr in (MODE..MODE + 0x60)
        .step_by(4)
        .chain((0x200082b8..0x200082d8).step_by(4))
    {
        write(addr, 0);
    }
    write(MODE, 1);
    write(MODE + 12, WINDOW as u32);
    write(MODE + 16, BUTTON as u32);
    write(BUTTON, 0x101);
    write(BUTTON + 4, PIN as u32);
    write(PIN, 18);
    write(BUTTON + 8, DEBOUNCE as u32);
    write(BUTTON + 12, 50);
    write(BUTTON + 16, 50);
}

fn init(request: u32) {
    setup();
    write(RECORD + 4, PAGE as u32);
    for (i, value) in [1, 16, 0, request].into_iter().enumerate() {
        write(PAGE + i * 4, value);
    }
    let crc: unsafe extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x775c9usize) };
    write(PAGE + 8, unsafe { crc(PAGE) });
    for offset in (0..16).step_by(4) {
        write(RECORD + 8 + offset, read(PAGE + offset));
    }
    assert!(!step(0, false));
    assert_eq!(read(MODE), 2);
    assert_eq!(read(WINDOW), 3277);
}

fn redirect() {
    assert_eq!(read(0x7c250), (RECORD + 8) as u32);
    for at in [0x7751c, 0x78bb0, 0x78bf0] {
        assert_eq!(read(at), 0x40011000);
        write(at, RTC as u32);
    }
    patch(0x7762a, 0xf04f, 0xf44f);
    patch(0x7762c, 0x40a0, 0x1000);
}

fn prepare() {
    redirect();
    patch(0x78a38, 0xe92d, 0x4770);
    patch(0x7c17e, 0x2210, 0x2000);
    patch(0x7c180, 0x2100, 0xbde0);
}

pub fn exercise() {
    prepare();
    patch(0x7c1ae, 0x6870, 0x2001);
    patch(0x7c1b0, 0xf7fc, 0xbde0);
    let saved = [read(RF + 4), read(APP + 4)];
    for [radio, app] in [saved, [saved[0], u32::MAX], [u32::MAX, u32::MAX]] {
        write(RF + 4, radio);
        write(APP + 4, app);
        init(0);
        assert!(!step(3276, false));
        assert_eq!(read(MODE), 2);
        assert!(!step(3277, false));
        assert_eq!(read(MODE), 5);
        for first in [0, 1638, 1639, 1640] {
            init(0);
            assert!(!step(first, false));
            assert!(!step(first, true));
            assert_eq!(read(DEBOUNCE), first + 1638);
            assert!(!step(3277, true));
            assert_eq!(read(MODE), if first <= 1639 { 3 } else { 5 });
            if first <= 1639 {
                assert!(!step(3278, false));
                assert!(!step(100000, false));
                assert_eq!(read(MODE), 3);
            }
        }
        init(0);
        assert!(!step(1640, true));
        assert_eq!(read(DEBOUNCE), 1638);
        assert_eq!(read(MODE), 2);
        assert!(!step(1641, true));
        assert_eq!(read(MODE), 3);
        init(0);
        assert!(!step(1, true));
        assert!(!step(1637, false));
        assert!(!step(3277, false));
        assert_eq!(read(MODE), 5);
        init(1);
        assert!(step(1, false));
        assert_eq!(read(RECORD + 20), 0);
        assert_eq!(read(PAGE + 12), 1);
        init(0);
        for offset in (0..16).step_by(4) {
            write(PAGE + offset, u32::MAX);
        }
        write(RECORD + 16, 0);
        assert!(!step(1, true));
        assert!(step(1639, true));
    }
    write(RF + 4, saved[0]);
    write(APP + 4, saved[1]);
}
