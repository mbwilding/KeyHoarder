#![no_std]
#![no_main]

#[path = "../../../boards/zsa-stm32f303/driver.rs"]
mod driver;
pub use driver::*;
use keyboards::{BOARD as MODEL, BOARD_WIRING as WIRING};
const A7_HIGH: bool = cfg!(feature = "expander-a7-high");

use crate::{
    scan::{STEPS, Scanner},
    store::{END, LAYOUT, Store},
};
use core::mem::MaybeUninit;
use core::panic::PanicInfo;
use embassy_executor::Executor;
use embassy_futures::{join::join3, yield_now};
use embassy_stm32::flash::Flash;
use embassy_time::{Duration, Instant, Ticker, Timer};
use keyboard_settings::Configuration;
const SCAN_PAUSE: Duration = Duration::from_micros(500);

#[path = "../../../boards/zsa-stm32f303/device.rs"]
mod device;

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
    let device::Board {
        driver,
        flash,
        mut status,
        mut bus,
        mut pins,
        #[cfg(feature = "ignition")]
        loader_pins,
        #[cfg(has_audio)]
        mut dac,
    } = device::init().await;
    let events = make_events();
    let mut store = Store::new(Flash::new_blocking(flash));
    store.boot(settings, saved());
    let id = mcu_stm32f303::device_id();
    let mut usb = Usb::with_platform(
        id,
        &events,
        &BusPowered,
        Controller {
            store,
            #[cfg(feature = "rom-dfu")]
            enter_dfu: device::enter_dfu,
            #[cfg(feature = "ignition")]
            loader_pins,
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
        use embassy_stm32::dac::DualValue;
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
