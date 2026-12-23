#![no_std]
#![no_main]

//! QEMU only. Simulate the documented S140 SVC interface on Cortex M4.
#[path = "../critical.rs"]
mod critical;
#[path = "../radio_trial/s140.rs"]
mod s140;

use core::{
    arch::{asm, naked_asm},
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};
use dygma_device::defy::trial::{Mail, Mode, Report, Stage};
use embassy_executor as _;
use embassy_nrf::{Peripherals, interrupt};

type Failure = (Stage, u32, u32);
type Trial = Result<u32, Failure>;
static STEP: AtomicU32 = AtomicU32::new(0);
static ITEM: AtomicU32 = AtomicU32::new(0);

fn scenario() -> u32 {
    unsafe { ptr::read_volatile(0x2004_0000 as *const u32) }
}

fn restart(_: Mail) -> ! {
    exit(99)
}

fn timeout_report(mode: Mode, detail: u32) {
    assert_eq!(mode, Mode::Pair);
    assert!(matches!(detail, 0x10 | 0x31 | 0x73 | 0x7e | 0xae));
}

#[cortex_m_rt::entry]
fn main() -> ! {
    s140::CONTINUOUS.store(scenario() == 31, Ordering::Relaxed);
    if scenario() >= 18 {
        pairing::saved::run();
    }
    if scenario() >= 7 {
        pairing::run();
    }
    let outcome =
        s140::require_disabled().and_then(|()| s140::test(unsafe { Peripherals::steal() }));
    let expected = match scenario() {
        0 => Ok(0x2000_5000),
        1 => Err((Stage::STACK, 1, 0x12)),
        2 => Err((Stage::MEMORY, 4, 0x2000_6000)),
        3 => Err((Stage::CHARACTERISTIC, 7, 0x12a4d)),
        4 => Err((Stage::ADVERTISING, 7, 0)),
        5 => Err((Stage::RECEIVE, 2, 0x301)),
        6 => Err((Stage::RECEIVE, 1, 0x001c_0026)),
        _ => exit(98),
    };
    assert_eq!(outcome, expected);
    if scenario() == 0 {
        assert_eq!(STEP.load(Ordering::Relaxed), 32);
        assert_eq!(ITEM.load(Ordering::Relaxed), 12);
    }
    exit(0)
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn SVCall() {
    naked_asm!("mov r0, sp", "b {}", sym handle);
}

fn bytes<const N: usize>(address: u32) -> [u8; N] {
    unsafe { ptr::read_unaligned(address as *const [u8; N]) }
}

fn read(address: u32) -> u32 {
    u32::from_le_bytes(bytes(address))
}

fn write<T>(address: u32, value: T) {
    unsafe { ptr::write_unaligned(address as *mut T, value) }
}

extern "C" fn handle(frame: &mut [u32; 8]) {
    let [a, b, c, d, _, _, pc, _] = *frame;
    let [id, op] = bytes(pc - 2);
    assert_eq!(op, 0xdf);
    let n = STEP.fetch_add(1, Ordering::Relaxed);
    frame[0] = dispatch(n, id, [a, b, c, d]);
}

fn dispatch(n: u32, id: u8, [a, b, c, d]: [u32; 4]) -> u32 {
    let case = scenario();
    if case >= 7 && n >= 27 {
        return pairing::dispatch(id, [a, b, c, d]);
    }
    match (n, id) {
        (0, 0x12) => write(a, u8::from(case == 1)),
        (1, 0x10) => {
            assert_eq!(bytes::<4>(a), [0, 16, 2, 1]);
            assert_eq!(b & 1, 1);
        }
        (2..=7, 0x69) => {
            let (kind, first, second) = [
                (0x20, 0x10001, 6),
                (0x40, 257, 0),
                (0x23, 0xf70001, 0),
                (1, 0, 0),
                (0xa1, 2400, 0),
                (0xa0, 0, 0),
            ][n as usize - 2];
            assert_eq!(
                (a, read(b), read(b + 4), read(b + 8), c),
                (kind, first, second, 0, 0x20005978)
            );
        }
        (8, 0x60) => {
            assert_eq!(read(a), 0x20005978);
            if case == 2 {
                write(a, 0x2000_6000u32);
                return 4;
            }
            write(a, 0x2000_5000u32);
        }
        (9, 0xa8) => {
            assert_eq!((a, read(b)), (1, 0x11812));
            write(c, 7u16);
        }
        (10..=26, 0xaa) => {
            let item = ITEM.fetch_add(1, Ordering::Relaxed);
            let (uuid, props, len) = [
                (0x2a4d, 18, 29),
                (0x2a4d, 18, 5),
                (0x2a4d, 18, 8),
                (0x2a4d, 18, 1),
                (0x2a22, 18, 8),
                (0x2a33, 18, 3),
                (0x2a4d, 14, 1),
                (0x2a32, 14, 1),
                (0x2a4a, 2, 4),
                (0x2a4b, 2, hid_reports::REPORT_MAP.len() as u32),
                (0x2a4e, 6, 1),
                (0x2a4c, 4, 1),
            ][item as usize];
            assert_eq!((a, read(b), read(read(c))), (7, props, 0x10000 | uuid));
            assert_eq!(
                bytes::<3>(read(c + 4)),
                [
                    if item == 11 { 0 } else { 0x41 },
                    if props & 12 == 0 { 0 } else { 0x41 },
                    2
                ]
            );
            assert_eq!((read(c + 8), read(c + 12)), (len, len));
            assert_ne!(read(c + 16), 0);
            if item < 6 {
                assert_eq!(bytes::<3>(read(b + 20)), [0x11, 0x41, 2])
            } else {
                assert_eq!(read(b + 20), 0)
            }
            if case == 3 {
                return 7;
            }
            let value = 10 + 4 * item as u16;
            write(d, [value, 0, if item < 6 { value + 1 } else { 0 }, 0]);
        }
        (11 | 13 | 15 | 17 | 21, 0xab) => {
            let i = ITEM.load(Ordering::Relaxed);
            assert_eq!((a, read(read(b))), (6 + 4 * i, 0x12908));
            assert_eq!(bytes::<3>(read(b + 4)), [0x41, 0, 2]);
            assert_eq!(
                bytes::<2>(read(b + 16)),
                if i == 7 { [1, 2] } else { [i as u8, 1] }
            );
            write(c, a as u16 + 2);
        }
        (27, 0x72) => {
            assert_eq!(bytes::<1>(a), [255]);
            assert_eq!(read(b + 4), 14);
            assert_eq!(bytes::<14>(read(b)), *b"\x02\x01\x04\x0a\x09Defy Test");
            assert_eq!(
                bytes::<24>(c),
                [
                    5, 0, 0, 0, 0, 0, 0, 0, 160, 0, 0, 0, 232, 3, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0
                ]
            );
            if case == 4 {
                return 7;
            }
            write(a, 2u8);
        }
        (28, 0x73) => {
            assert_eq!((a, b), (2, 1));
            cortex_m::peripheral::NVIC::pend(interrupt::EGU2_SWI2);
        }
        (29, 0x4b) => return 5,
        (30, 0x61) => {
            assert_eq!(u16::from_le_bytes(bytes(b)), 500);
            write(a, 0x001c_0026u32);
            write(a + 8, if case == 5 { 0x301u32 } else { 0x201 });
            write(b, if case == 6 { 11u16 } else { 28 });
        }
        (31, 0x11) => (),
        _ => exit(100 + n),
    }
    0
}

fn exit(status: u32) -> ! {
    let args = [0x20026u32, status];
    unsafe { asm!("bkpt 0xab",in("r0")0x20u32,in("r1")args.as_ptr(),options(noreturn)) }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    exit(info.location().map_or(1, |l| l.line()))
}

#[path = "radio_guest/pairing.rs"]
mod pairing;

async fn with_timeout<F: Future>(duration: embassy_time::Duration, f: F) -> Result<F::Output, ()> {
    static RENEWALS: AtomicU32 = AtomicU32::new(0);
    if scenario() == 31
        && duration.as_secs() == u64::from(dygma_device::defy::trial::typing::SECONDS)
        && RENEWALS.fetch_add(1, Ordering::Relaxed) < 2
    {
        assert!(embassy_futures::poll_once(core::pin::pin!(f)).is_pending());
        return Err(());
    }
    Ok(f.await)
}
