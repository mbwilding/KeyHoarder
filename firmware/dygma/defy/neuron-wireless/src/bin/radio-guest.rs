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

include!("../radio_trial/svc.rs");
include!("../radio_trial/dock_power.rs");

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
    if (34..40).contains(&scenario()) {
        let result = dock_vbus(|| {
            assert!(matches!(scenario(), 34 | 35));
            scenario() == 35
        });
        let (expected, calls) = match scenario() {
            34 => (Ok(false), 1),
            35 => (Ok(true), 1),
            36 => (Ok(false), 2),
            37 => (Ok(true), 2),
            38 => (Err(4), 1),
            39 => (Err(5), 2),
            _ => exit(98),
        };
        assert_eq!(result, expected);
        assert_eq!(STEP.load(Ordering::Relaxed), calls);
        exit(0)
    }
    s140::CONTINUOUS.store(scenario() == 31, Ordering::Relaxed);
    if (42..52).contains(&scenario()) {
        use dygma_neuron_wireless::ble_host::startup::Resources;
        require_disabled().unwrap();
        let p = unsafe { Peripherals::steal() };
        let core = cortex_m::Peripherals::take().unwrap();
        if scenario() >= 44 {
            let bits = scenario() - 44;
            assert_eq!(
                s140::power_trace(
                    s140::resources!(p),
                    &core.NVIC,
                    bits & 4 != 0,
                    [bits & 2 != 0, bits & 1 != 0]
                ),
                Ok(0x2000_5000)
            );
            exit(0)
        }
        let status = if scenario() == 42 { *b"0XX" } else { *b"143" };
        assert_eq!(
            s140::trace(s140::resources!(p), &core.NVIC, status),
            Ok(0x2000_5000)
        );
        exit(0)
    }
    if scenario() >= 18 {
        pairing::saved::run();
    }
    if scenario() >= 7 {
        pairing::run();
    }
    let outcome = require_disabled().and_then(|()| s140::test(unsafe { Peripherals::steal() }));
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
        assert_eq!(
            STEP.load(Ordering::Relaxed),
            if cfg!(feature = "ble-config") { 36 } else { 32 }
        );
        assert_eq!(
            ITEM.load(Ordering::Relaxed),
            if cfg!(feature = "ble-config") { 14 } else { 12 }
        );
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
    if (34..40).contains(&case) {
        assert_eq!([b, c, d], [0; 3]);
        match (n, id) {
            (0, 0x12) if case == 38 => return 4,
            (0, 0x12) => write(a, u8::from(case >= 36)),
            (1, 0x50) if case == 39 => return 5,
            (1, 0x50) => write(a, 2u32 | u32::from(case == 37)),
            _ => panic!(),
        }
        return 0;
    }
    #[cfg(feature = "ble-config")]
    let n = match n {
        27 | 29 => 26,
        28 | 30 => 21,
        31.. => n - 4,
        _ => n,
    };
    #[cfg(feature = "ble-config")]
    if id == 0xad && b == 59 {
        assert_eq!((a, read(c), d), (3, 2, 0));
        write(read(c + 4), 0u16);
        return 0;
    }
    if (matches!(case, 7..42 | 52)) && n >= 27 {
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
                (
                    0x2a4b,
                    2,
                    dygma_neuron_wireless::bluetooth::gatt::Characteristic::ReportMap
                        .initial()
                        .len() as u32,
                ),
                (0x2a4e, 6, 1),
                (0x2a4c, 4, 1),
                (0x2a4d, 18, 20),
                (0x2a4d, 12, 20),
            ][item as usize];
            assert_eq!((a, read(b), read(read(c))), (7, props, 0x10000 | uuid));
            assert_eq!(
                bytes::<3>(read(c + 4)),
                [
                    if matches!(item, 11 | 13) { 0 } else { 0x41 },
                    if props & 12 == 0 { 0 } else { 0x41 },
                    2
                ]
            );
            assert_eq!((read(c + 8), read(c + 12)), (len, len));
            assert_ne!(read(c + 16), 0);
            if item < 6 || item == 12 {
                assert_eq!(bytes::<3>(read(b + 20)), [0x11, 0x41, 2])
            } else {
                assert_eq!(read(b + 20), 0)
            }
            if case == 3 {
                return 7;
            }
            let value = 10 + 4 * item as u16;
            write(
                d,
                [
                    value,
                    0,
                    if item < 6 || item == 12 { value + 1 } else { 0 },
                    0,
                ],
            );
        }
        (11 | 13 | 15 | 17 | 21, 0xab) => {
            let i = ITEM.load(Ordering::Relaxed);
            assert_eq!((a, read(read(b))), (6 + 4 * i, 0x12908));
            assert_eq!(bytes::<3>(read(b + 4)), [0x41, 0, 2]);
            assert_eq!(
                bytes::<2>(read(b + 16)),
                match i {
                    7 => [1, 2],
                    13 => [5, 1],
                    14 => [5, 2],
                    _ => [i as u8, 1],
                }
            );
            write(c, a as u16 + 2);
        }
        (27, 0x72) => {
            assert_eq!(bytes::<1>(a), [255]);
            assert_eq!(read(b + 4), 14);
            assert_eq!(
                bytes::<14>(read(b)),
                match case {
                    42 => *b"\x02\x01\x04\x0a\x09Defy K0XX",
                    43 => *b"\x02\x01\x04\x0a\x09Defy K143",
                    44 => *b"\x02\x01\x04\x0a\x09Defy P000",
                    45 => *b"\x02\x01\x04\x0a\x09Defy P001",
                    46 => *b"\x02\x01\x04\x0a\x09Defy P010",
                    47 => *b"\x02\x01\x04\x0a\x09Defy P011",
                    48 => *b"\x02\x01\x04\x0a\x09Defy P100",
                    49 => *b"\x02\x01\x04\x0a\x09Defy P101",
                    50 => *b"\x02\x01\x04\x0a\x09Defy P110",
                    51 => *b"\x02\x01\x04\x0a\x09Defy P111",
                    _ => *b"\x02\x01\x04\x0a\x09Defy Test",
                }
            );
            assert_eq!(
                bytes::<24>(c),
                [
                    5,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    160,
                    0,
                    0,
                    0,
                    if case >= 44 { 44 } else { 232 },
                    if case >= 44 { 1 } else { 3 },
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0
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

#[cfg(feature = "ble-config")]
fn bonds_writable(at: u32, len: usize) -> bool {
    let pages = dygma_device::defy::memory::BONDS;
    at >= pages.start && at as usize + len <= pages.end as usize
}

static SETTLE: AtomicU32 = AtomicU32::new(0);

async fn settle() {
    core::future::poll_fn(|_| {
        if SETTLE.load(Ordering::Relaxed) == 0 {
            return core::task::Poll::Pending;
        }
        SETTLE.fetch_sub(1, Ordering::Relaxed);
        core::task::Poll::Ready(())
    })
    .await
}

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
