#![no_std]
#![no_main]

mod spis;

use core::panic::PanicInfo;
use defy_core::wired::Port;
use embassy_executor::Spawner;
use embassy_futures::join::join4;
use embassy_nrf::{
    bind_interrupts,
    config::{Config, Debug, HfclkSource},
    gpio::{Input, Pull},
    interrupt::{self, InterruptExt, Priority},
    pac, peripherals,
    usb::{self, vbus_detect},
};
use embassy_time::{Instant, Timer};
use neuron_wireless::{Events, Usb, wired::Bridge};

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<peripherals::USBD>;
    CLOCK_POWER => vbus_detect::InterruptHandler;
});

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut config = Config::default();
    config.debug = Debug::NotConfigured;
    config.hfclk_source = HfclkSource::ExternalXtal;
    config.time_interrupt_priority = Priority::P6;
    let p = embassy_nrf::init(config);

    interrupt::USBD.set_priority(Priority::P2);
    interrupt::CLOCK_POWER.set_priority(Priority::P6);
    let vbus = vbus_detect::HardwareVbusDetect::new(Irqs);
    let driver = usb::Driver::new(p.USBD, Irqs, vbus);
    let device_id = [pac::FICR.deviceid(0).read(), pac::FICR.deviceid(1).read()];
    let events = Events::new();
    let mut usb = Usb::new(device_id, &events);
    let bridge = Bridge::new(&events);
    let reset_one = Input::new(p.P0_28, Pull::None);
    let reset_two = Input::new(p.P0_29, Pull::None);
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    let now_ms = || Instant::now().as_millis() as u32;
    let housekeeping = async {
        loop {
            bridge.tick(now_ms(), [reset_one.is_high(), reset_two.is_high()]);
            Timer::after_millis(1).await;
        }
    };
    join4(
        bridge.serve(Port::One, one, now_ms),
        bridge.serve(Port::Two, two, now_ms),
        housekeeping,
        usb.run(driver),
    )
    .await;
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        cortex_m::asm::wfe();
    }
}
