#![no_std]
#![no_main]

#[path = "rearm/burst.rs"]
mod burst;
#[path = "spis-replay/frames.rs"]
mod frames;
#[path = "rearm/handoff.rs"]
mod handoff;
#[cfg(feature = "registration-replay")]
#[path = "rearm/registration.rs"]
mod registration;
#[cfg(feature = "registration-replay")]
#[path = "rearm/startup.rs"]
mod startup;
mod spis {
    include!("../../../firmware/dygma/defy/neuron-wireless/src/spis.rs");

    #[cfg(feature = "rearm-tracked")]
    pub fn completion_pending() -> bool {
        scan_completions(|| {})
    }

    #[cfg(feature = "rearm-tracked")]
    pub const SIGNALS_PER_BUS: usize = HEADERS + 1;

    #[cfg(feature = "rearm-tracked")]
    pub fn scan_completions(mut before: impl FnMut()) -> bool {
        [&ONE, &TWO].iter().any(|bus| {
            bus.done.iter().any(|signal| {
                before();
                signal.signaled()
            })
        })
    }
}
#[path = "rearm/stock_hid.rs"]
mod stock_hid;

use core::{
    mem::transmute,
    ptr::{read_volatile, write_volatile},
};
use dygma_neuron_wireless::{Events, bridge::Bridge};
use dygma_protocol::{HAS_KEYS, SLOT_SIZE, spi::MAX_TRANSFER};
use dygma_split_link::wired::Port;
#[cfg(feature = "rearm-interrupt")]
use embassy_executor::InterruptExecutor;
use embassy_executor::raw::Executor;
use embassy_nrf::interrupt::{self, InterruptExt, Priority};

#[cfg(feature = "rearm-interrupt")]
static IRQ: InterruptExecutor = InterruptExecutor::new();
const BASE: [usize; 2] = [0x20002000, 0x20003000];
const PEND: usize = 0xe000e200;
const MASK: [u32; 2] = [1 << 4, 1 << 6];
const CONFIG: usize = 0x20001000;
const DEFER_ACQUIRED: u32 = 32;
const ACQUIRE: usize = 0x24;
const RELEASE: usize = 0x28;
const END: usize = 0x104;
const ACQUIRED: usize = 0x128;

fn get(addr: usize) -> u32 {
    unsafe { read_volatile(addr as *const u32) }
}

fn put(addr: usize, value: u32) {
    unsafe { write_volatile(addr as *mut u32, value) }
}

#[cfg(feature = "rearm-interrupt")]
#[unsafe(no_mangle)]
unsafe extern "C" fn EGU0_SWI0() {
    unsafe { IRQ.on_interrupt() }
}

#[embassy_executor::task]
async fn sockets() {
    let p = unsafe { embassy_nrf::Peripherals::steal() };
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    drain(&bridge);
    bridge
        .run(one, two, || embassy_time::Instant::now().as_millis() as u32)
        .await
}

fn drain(bridge: &Bridge) {
    for port in [Port::One, Port::Two] {
        let mut reply = [0; MAX_TRANSFER];
        for _ in 0..64 {
            bridge.transfer(port, 0, &[0xff; 2]).unwrap();
            bridge.response(port, &mut reply);
            if reply[1] == 0x82 {
                break;
            }
            bridge.transfer(port, 0, &[2, 2]).unwrap();
            bridge.transfer(port, 0, &[0xff; 34]).unwrap();
        }
    }
}

fn stock_irq(i: usize) {
    let handler: unsafe extern "C" fn() = unsafe { transmute([0x3c059usize, 0x3c069][i]) };
    unsafe { handler() };
    if get(BASE[i] + ACQUIRE) == 1 {
        put(BASE[i] + ACQUIRE, 0);
        if get(CONFIG) & DEFER_ACQUIRED == 0 {
            put(BASE[i] + ACQUIRED, 1);
            put(PEND, MASK[i]);
        } else if i == 1 {
            for base in BASE {
                put(base + ACQUIRED, 1);
            }
            put(PEND, MASK[0] | MASK[1]);
        }
    }
}

extern "C" fn first() {
    stock_irq(0)
}

extern "C" fn second() {
    stock_irq(1)
}

fn stock_init(i: usize) {
    // The guest supplies the link, HAL and nrfx state normally set up during board startup.
    let link = 0x20010000 + i * 0x100;
    let hal = link + 0x40;
    let instance = link + 0x60;
    let state = 0x2000c0f8 + i * 28;
    put(state + 8, 0x32d55);
    put(state + 20, 1);
    put(state + 24, hal as u32);
    put(instance, BASE[i] as u32);
    put(instance + 4, i as u32);
    put(hal, 1);
    put(hal + 4, instance as u32);
    put(link, 0x100);
    put(link + 4, hal as u32);
    put(link + 0x1c, 128);
    put(link + 0x30, 1000);
    put(link + 0x38, (link + 0x80) as u32);
    put(link + 0x3c, 0x4089d);
    let buffer: unsafe extern "C" fn(usize, u32) -> u32 = unsafe { transmute(0x32683usize) };
    let mutex: unsafe extern "C" fn(usize) = unsafe { transmute(0x32c9dusize) };
    let listen: unsafe extern "C" fn(usize, u32) = unsafe { transmute(0x327a5usize) };
    unsafe {
        for offset in [12, 16, 20, 24] {
            assert_eq!(buffer(link + offset, 130), 0);
        }
        mutex(link + 32);
        mutex(link + 36);
        listen(link, 0x82);
    }
    assert_eq!(get(BASE[i] + ACQUIRE), 1);
    put(BASE[i] + ACQUIRE, 0);
    put(BASE[i] + ACQUIRED, 1);
    put(PEND, MASK[i]);
}

#[inline(never)]
#[unsafe(no_mangle)]
fn measure(mask: u32, busy: bool) {
    put(PEND, mask);
    if busy {
        work()
    }
}

#[inline(never)]
fn work() {
    unsafe { core::arch::asm!(".rept 512", "nop", ".endr", options(nostack)) }
}

#[inline(never)]
#[unsafe(no_mangle)]
fn passed() -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}

fn check(base: usize, code: u8) {
    assert_eq!(get(base + RELEASE), 1);
    assert_eq!(get(base + END), 0);
    assert_eq!(get(base + 0x538), 130);
    assert_eq!(get(base + 0x548), 2);
    let tx = get(base + 0x544) as *const u8;
    unsafe { assert_eq!([read_volatile(tx), read_volatile(tx.add(1))], [2, code]) }
}

#[cortex_m_rt::entry]
fn main() -> ! {
    if embassy_nrf::pac::SPIS1.as_ptr() as usize != BASE[0] {
        loop {
            cortex_m::asm::wfe()
        }
    }
    assert_eq!(embassy_nrf::pac::SPIS2.as_ptr() as usize, BASE[1]);
    put(0x20004504, 33);
    let config = get(CONFIG);
    if config == 195 {
        stock_hid::run();
    }
    put(CONFIG, config & !DEFER_ACQUIRED);
    let mode = config & 3;
    let count = (config >> 8) as usize;
    let ports = if config & 4 != 0 {
        0..2
    } else if config & 16 != 0 {
        1..2
    } else {
        0..1
    };
    let busy = config & 8 != 0;
    // Embassy Cortex M uses usize::MAX to select SEV for thread wakes.
    let thread = cortex_m::singleton!(:Executor=Executor::new(usize::MAX as *mut ())).unwrap();
    for base in BASE {
        put(base + 0x400, 1);
    }
    // AN386 uses IRQ 6 in place of IRQ 35.
    let vectors = 0x20008000;
    unsafe { core::ptr::copy_nonoverlapping(0x80000 as *const u8, vectors as *mut u8, 256) };
    put(vectors + 4 * (16 + 6), get(0x80000 + 4 * (16 + 35)));
    if mode == 0 {
        put(vectors + 4 * (16 + 4), first as *const () as u32);
        put(vectors + 4 * (16 + 6), second as *const () as u32);
    }
    put(0xe000ed08, vectors as u32);
    interrupt::TWISPI1.set_priority(Priority::P6);
    interrupt::GPIOTE.set_priority(Priority::P6);
    put(0xe000e100, MASK[0] | MASK[1]);
    #[cfg(feature = "registration-replay")]
    if config & 0x4000 != 0 {
        registration::run(config);
    }
    if burst::profile::selected(config) {
        burst::profile::run(thread, config >> 12);
    }
    match mode {
        3 if config & (64 | 128) != 0 => burst::run(config & 128 != 0),
        3 => handoff::run(),
        0 => {
            put(0x200099f0, 0x20011000);
            stock_init(0);
            stock_init(1);
        }
        1 => {
            thread.spawner().spawn(sockets().unwrap());
            unsafe { thread.poll() };
        }
        #[cfg(feature = "rearm-interrupt")]
        2 => {
            interrupt::EGU0_SWI0.set_priority(Priority::P7);
            IRQ.start(interrupt::EGU0_SWI0).spawn(sockets().unwrap());
        }
        _ => panic!(),
    }
    for base in BASE {
        check(base, 0x82);
    }
    for grant in [true, false] {
        if grant && count == 0 {
            continue;
        }
        for i in ports.clone() {
            let base = BASE[i];
            let data = frames::frame(i as u8 + 1, HAS_KEYS, &[1, 0, 0, 0, 0], count);
            let bytes: &[u8] = if grant {
                &[2, 1]
            } else if count == 0 {
                &[0xff; 2]
            } else {
                &data[..2 + SLOT_SIZE * count]
            };
            unsafe {
                core::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    get(base + 0x534) as *mut u8,
                    bytes.len(),
                )
            };
            put(base + 0x53c, bytes.len() as u32);
            put(base + 0x54c, 2);
            put(base + 0x440, 0);
            put(base + RELEASE, 0);
            put(base + END, 1);
            if mode != 0 {
                put(base + ACQUIRED, 1);
            }
        }
        let mask = ports.clone().fold(0, |bits, i| bits | MASK[i]);
        if grant {
            put(PEND, mask)
        } else {
            put(CONFIG, config);
            measure(mask, busy)
        }
        if mode == 1 {
            unsafe { thread.poll() };
        }
        for i in ports.clone() {
            let base = BASE[i];
            check(base, if count == 0 { 0x82 } else { 0x80 });
            if mode == 0 && !grant && count != 0 {
                let link = 0x20010000 + i * 0x100;
                assert_eq!(get(link + 0x80 + 0x24) & 0xff00, 0x100);
                let buf = get(link + 16) as usize;
                assert_eq!(get(buf + 8) >> 16, (SLOT_SIZE * count) as u32);
            }
        }
    }
    passed()
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    if cfg!(feature = "registration-replay") || burst::profile::selected(get(CONFIG)) {
        burst::profile::print(format_args!("failed {info}"));
    }
    cortex_m::peripheral::SCB::sys_reset()
}
