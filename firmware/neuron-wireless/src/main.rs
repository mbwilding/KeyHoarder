#![no_std]
#![no_main]

mod power;
mod spis;

use core::{panic::PanicInfo, pin::Pin, task::Context};
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_nrf::{
    bind_interrupts,
    config::{Config, Debug, HfclkSource},
    gpio::{Input, Pull},
    interrupt::{self, InterruptExt, Priority},
    pac, peripherals, usb,
};
use embassy_time::{Instant, Timer};
use neuron_wireless::{Events, Usb, vbus::StartupVbus, wired::Bridge};

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<peripherals::USBD>;
    CLOCK_POWER => power::InterruptHandler;
});

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut config = Config::default();
    config.debug = Debug::NotConfigured;
    config.hfclk_source = HfclkSource::ExternalXtal;
    config.time_interrupt_priority = Priority::P6;
    let p = embassy_nrf::init(config);

    interrupt::USBD.set_priority(Priority::P2);
    let vbus = StartupVbus::new(power::init(Irqs), &power::PULLUP_REMOVED, power::live_power);
    let driver = usb::Driver::new(p.USBD, Irqs, vbus);
    let device_id = [pac::FICR.deviceid(0).read(), pac::FICR.deviceid(1).read()];
    let events = Events::new();
    let mut usb = Usb::new(device_id, &events, &power::Session);
    let info = pac::FICR.info();
    usb.chip_info = Some([
        info.part().read().0,
        info.variant().read().0,
        info.package().read().0,
        info.ram().read().0,
        info.flash().read().0,
    ]);
    #[cfg(feature = "n2-reboot")]
    usb.enable_n2_reboot(embassy_nrf::nvmc::Nvmc::new(p.NVMC));
    let bridge = Bridge::new(&events);
    let reset_one = Input::new(p.P0_28, Pull::None);
    let reset_two = Input::new(p.P0_29, Pull::None);
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    let now_ms = || Instant::now().as_millis() as u32;
    let mut timer = None::<Timer>;
    let housekeeping = |cx: &mut Context<'_>, service: &mut dyn FnMut()| {
        while timer
            .as_mut()
            .is_none_or(|delay| Pin::new(delay).poll(cx).is_ready())
        {
            events.sample_vbus(pac::POWER.usbregstatus().read().vbusdetect());
            bridge.tick_with_service(
                now_ms(),
                [reset_one.is_high(), reset_two.is_high()],
                service,
            );
            timer = Some(Timer::after_millis(1));
        }
    };
    join(
        bridge.run_with_housekeeping(one, two, now_ms, housekeeping),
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
