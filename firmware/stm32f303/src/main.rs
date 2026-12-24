#![no_std]
#![no_main]

#[path = "driver.rs"]
mod driver;
pub use driver::*;
use keyboards::{BOARD as MODEL, BOARD_WIRING as WIRING};
const A7_HIGH: bool = cfg!(feature = "expander-a7-high");

use crate::{
    scan::{Left, STEPS, Scanner},
    store::{END, LAYOUT, Store},
    wiring::{ELECTRICAL_COLUMNS, HALF_ROWS},
};
use core::mem::MaybeUninit;
use core::panic::PanicInfo;
use embassy_executor::Executor;
use embassy_futures::{join::join3, yield_now};
use embassy_stm32::flash::Flash;
use embassy_stm32::{
    Config, bind_interrupts,
    gpio::{Input, Level, Output, Pull, Speed},
    i2c::{self, I2c, Master},
    mode::Blocking,
    peripherals, rcc,
    time::Hertz,
    uid, usb,
};
use embassy_time::{Duration, Instant, Ticker, Timer};
use keyboard_settings::Configuration;
const CORE_HZ: u32 = 72_000_000;
/// Time for a driven row to reach the columns when the right half is absent.
const SETTLE_CYCLES: u32 = CORE_HZ / 1_000_000 * 30;
const I2C_TIMEOUT: Duration = Duration::from_millis(5);
const SCAN_PAUSE: Duration = Duration::from_micros(500);
/// How long D+ is held low so the host sees the loader's device leave.
const DETACH: Duration = Duration::from_millis(20);

bind_interrupts!(struct Irqs {
    USB_LP_CAN_RX0 => usb::InterruptHandler<peripherals::USB>;
});

#[cfg(feature = "rom-dfu")]
#[unsafe(link_section = ".uninit.dfu")]
static mut DFU: MaybeUninit<u32> = MaybeUninit::uninit();

#[cfg(feature = "rom-dfu")]
const REQUEST: u32 = 0x4d4f4f4e;

#[cfg(feature = "rom-dfu")]
fn enter_dfu() -> ! {
    cortex_m::interrupt::disable();
    // No USB tasks or interrupts run again before reset.
    unsafe {
        let _detach = Output::new(peripherals::PA12::steal(), Level::Low, Speed::Low);
        cortex_m::asm::delay(CORE_HZ / 20);
        core::ptr::addr_of_mut!(DFU).write_volatile(MaybeUninit::new(REQUEST));
        cortex_m::peripheral::SCB::sys_reset();
    }
}

#[cfg(feature = "rom-dfu")]
core::arch::global_asm!(
    ".section .text.__pre_init, \"ax\"",
    ".global __pre_init",
    ".type __pre_init,%function",
    ".thumb_func",
    "__pre_init:",
    "ldr r0, ={marker}",
    "ldr r1, [r0]",
    "movs r2, #0",
    "str r2, [r0]",
    "ldr r2, ={request}",
    "cmp r1, r2",
    "bne 2f",
    "ldr r0, =0x1fffd800",
    "ldr r1, =0xe000ed08",
    "str r0, [r1]",
    "dsb",
    "isb",
    "ldr sp, [r0]",
    "ldr r1, [r0, #4]",
    "bx r1",
    "2: b reset_peripherals",
    ".ltorg",
    marker = sym DFU,
    request = const REQUEST,
);

// The vendor loader jumps here with whatever it left running. Before memory is set up: stop
// the loader's SysTick, mask and clear
// every interrupt it may have enabled, drop pending SysTick and PendSV, then allow interrupts
// and faults again.
#[cfg(feature = "ignition")]
core::arch::global_asm!(
    ".section .text.__pre_init, \"ax\"",
    ".global __pre_init",
    ".type __pre_init,%function",
    ".thumb_func",
    "__pre_init:",
    "b reset_peripherals",
);

core::arch::global_asm!(
    ".section .text.reset_peripherals, \"ax\"",
    ".global reset_peripherals",
    ".type reset_peripherals,%function",
    ".thumb_func",
    "reset_peripherals:",
    "movs r1, #0",
    "ldr r0, =0xe000e010",
    "str r1, [r0]",
    "msr basepri, r1",
    "mvn r1, #0",
    "ldr r0, =0xe000e180",
    "ldr r2, =0xe000e280",
    "movs r3, #8",
    "1:",
    "str r1, [r0], #4",
    "str r1, [r2], #4",
    "subs r3, #1",
    "bne 1b",
    "ldr r0, =0xe000ed04",
    "ldr r1, =0x0a000000",
    "str r1, [r0]",
    "cpsie f",
    "cpsie i",
    "bx lr",
    ".ltorg",
);

struct Pins {
    rows: [Output<'static>; HALF_ROWS],
    columns: [Input<'static>; ELECTRICAL_COLUMNS],
}

impl Left for Pins {
    fn drive(&mut self, row: usize, high: bool) {
        self.rows[row].set_level(high.into());
    }

    fn columns(&mut self) -> u8 {
        self.columns
            .iter()
            .enumerate()
            .fold(0, |bits, (column, pin)| {
                bits | u8::from(pin.is_high()) << column
            })
    }

    fn settle(&mut self) {
        cortex_m::asm::delay(SETTLE_CYCLES);
    }
}

struct Wire(I2c<'static, Blocking, Master>);

impl Bus for Wire {
    fn write(&mut self, address: u8, bytes: &[u8]) -> bool {
        self.0.blocking_write(address, bytes).is_ok()
    }

    fn read(&mut self, address: u8, register: u8, out: &mut [u8]) -> bool {
        self.0
            .blocking_write_read(address, &[register], out)
            .is_ok()
    }
}

/// The settings live in the core coupled memory, which nothing else uses, so main RAM keeps
/// room for the stack.
#[unsafe(link_section = ".ccm")]
static mut SETTINGS: MaybeUninit<Configuration> = MaybeUninit::uninit();

const _: () = assert!(size_of::<Configuration>() <= 0x2000);

#[inline(never)]
fn settings() -> &'static mut Configuration {
    // Called once, before the executor.
    unsafe { (*core::ptr::addr_of_mut!(SETTINGS)).write(const { Configuration::new() }) }
}

/// The settings slots as mapped flash. Only for start-up, before anything can save.
fn saved() -> &'static [u8] {
    let base = embassy_stm32::flash::FLASH_BASE + LAYOUT.base as usize;
    unsafe { core::slice::from_raw_parts(base as *const u8, (END - LAYOUT.base) as usize) }
}

fn now_ms() -> u32 {
    Instant::now().as_millis() as u32
}

#[cortex_m_rt::entry]
fn main() -> ! {
    static mut EXECUTOR: MaybeUninit<Executor> = MaybeUninit::uninit();
    let settings = settings();
    let executor = EXECUTOR.write(Executor::new());
    executor.run(|spawner| spawner.spawn(run(settings).unwrap()))
}

#[inline(never)]
fn make_events() -> Events {
    Events::new()
}

#[embassy_executor::task]
async fn run(settings: &'static mut Configuration) {
    let mut config = Config::default();
    config.rcc.hse = Some(rcc::Hse {
        freq: Hertz::mhz(8),
        mode: rcc::HseMode::Oscillator,
    });
    config.rcc.pll = Some(rcc::Pll {
        src: rcc::PllSource::HSE,
        prediv: rcc::PllPreDiv::DIV1,
        mul: rcc::PllMul::MUL9,
    });
    config.rcc.sys = rcc::Sysclk::PLL1_P;
    config.rcc.ahb_pre = rcc::AHBPrescaler::DIV1;
    config.rcc.apb1_pre = rcc::APBPrescaler::DIV2;
    config.rcc.apb2_pre = rcc::APBPrescaler::DIV2;
    let mut p = embassy_stm32::init(config);

    // D+ has a fixed pull-up, so a start from the loader looks like the same device to the
    // host until the line is held low.
    let detach = Output::new(p.PA12.reborrow(), Level::Low, Speed::Low);
    let mut status = [
        Output::new(p.PB5, Level::Low, Speed::Low),
        Output::new(p.PB4, Level::Low, Speed::Low),
    ];
    let mut pins = Pins {
        rows: [
            Output::new(p.PB10, Level::Low, Speed::Low),
            Output::new(p.PB11, Level::Low, Speed::Low),
            Output::new(p.PB12, Level::Low, Speed::Low),
            Output::new(p.PB13, Level::Low, Speed::Low),
            Output::new(p.PB14, Level::Low, Speed::Low),
            Output::new(p.PB15, Level::Low, Speed::Low),
        ],
        columns: [
            Input::new(p.PA0, Pull::Down),
            Input::new(p.PA1, Pull::Down),
            Input::new(p.PA2, Pull::Down),
            Input::new(p.PA3, Pull::Down),
            Input::new(p.PA6, Pull::Down),
            Input::new(p.PA7, Pull::Down),
            Input::new(p.PB0, Pull::Down),
        ],
    };
    let mut i2c = i2c::Config::default();
    i2c.frequency = Hertz::khz(400);
    i2c.timeout = I2C_TIMEOUT;
    let mut bus = Wire(I2c::new_blocking(p.I2C1, p.PB6, p.PB7, i2c));
    if MODEL.leds != 0 {
        lighting::shut_down(&mut bus, lighting::LEFT);
        lighting::shut_down(&mut bus, lighting::RIGHT);
    }

    Timer::after(DETACH).await;
    drop(detach);
    let driver = usb::Driver::new(p.USB, Irqs, p.PA12, p.PA11);
    let id = uid::uid();
    let word = |at: usize| u32::from_le_bytes([id[at], id[at + 1], id[at + 2], id[at + 3]]);
    let events = make_events();
    let mut store = Store::new(Flash::new_blocking(p.FLASH));
    store.boot(settings, saved());
    let id = [word(0) ^ word(8), word(4)];
    let mut usb = Usb::with_platform(
        id,
        &events,
        &BusPowered,
        Controller {
            store,
            #[cfg(feature = "rom-dfu")]
            enter_dfu,
            #[cfg(feature = "ignition")]
            loader_pins: (p.PA9, p.PA8),
        },
    );

    let tick = async {
        let mut ticker = Ticker::every(Duration::from_millis(1));
        loop {
            events.tick(now_ms());
            ticker.next().await;
        }
    };
    let scan = async {
        let mut scanner = Scanner::default();
        let mut lights = lighting::Lights::default();
        loop {
            let now = now_ms();
            scanner.begin(&mut bus, now);
            for step in 0..STEPS {
                scanner.step(&mut pins, &mut bus, now, step);
                yield_now().await;
            }
            let rows = scanner.finish(now);
            events.wired_sample(rows);
            events.scan_rows(rows, &mut || {});
            let now = now_ms();
            if events.online() {
                events
                    .keyboard
                    .borrow_mut()
                    .tick_idle(now, true, |out| events.output(out));
            }
            if MODEL.features.lighting {
                let layer = lights.update(
                    &mut bus,
                    now,
                    scanner.right_present(),
                    events.online().then_some(&events.display.borrow().state),
                    rows,
                );
                scanner.status(&mut bus, now, layer);
                for (bit, pin) in status.iter_mut().enumerate() {
                    pin.set_level((layer & (1 << bit) != 0).into());
                }
            }
            Timer::after(SCAN_PAUSE).await;
        }
    };
    let connection = core::pin::pin!(usb.run_with(driver, settings));
    let controller = join3(tick, scan, connection);
    #[cfg(not(has_audio))]
    controller.await;
    #[cfg(has_audio)]
    {
        use embassy_stm32::dac::{Dac, DualValue};
        let mut dac = Dac::new_blocking(p.DAC1, p.PA4, p.PA5);
        let speaker = async {
            let mut high = false;
            loop {
                let delay = events.keyboard.borrow().audio.half_period_us();
                let (amplitude, wait): (u8, u32) = match delay {
                    Some(us) if events.online() => {
                        high = !high;
                        (if high { 152 } else { 104 }, us)
                    }
                    _ => (128, 2000),
                };
                dac.set(DualValue::Bit8(amplitude, amplitude.wrapping_neg()));
                Timer::after_micros(u64::from(wait)).await;
            }
        };
        embassy_futures::join::join(controller, speaker).await;
    }
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        cortex_m::asm::wfe();
    }
}
