#![no_std]
#![no_main]

use core::panic::PanicInfo;
use embassy_executor::Spawner;
use embassy_nrf::{
    bind_interrupts,
    config::{Config, Debug, HfclkSource},
    interrupt::{self, InterruptExt, Priority},
    pac, peripherals,
    usb::{self, vbus_detect},
};

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<peripherals::USBD>;
    CLOCK_POWER => vbus_detect::InterruptHandler;
});

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut config = Config::default();
    config.debug = Debug::NotConfigured;
    config.hfclk_source = HfclkSource::ExternalXtal;
    let p = embassy_nrf::init(config);

    interrupt::USBD.set_priority(Priority::P2);
    interrupt::CLOCK_POWER.set_priority(Priority::P6);
    let vbus = vbus_detect::HardwareVbusDetect::new(Irqs);
    let driver = usb::Driver::new(p.USBD, Irqs, vbus);
    let device_id = [pac::FICR.deviceid(0).read(), pac::FICR.deviceid(1).read()];
    let events = neuron_wireless::Events::new();
    neuron_wireless::Usb::new(device_id, &events)
        .run(driver)
        .await;
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        cortex_m::asm::wfe();
    }
}
