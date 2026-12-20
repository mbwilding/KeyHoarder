#![no_std]
#![no_main]

#[cfg(any(feature = "half-probe", feature = "half-capture"))]
mod half_probe;
mod power;
mod spis;

use core::{panic::PanicInfo, pin::Pin, task::Context};
use dygma_neuron_wireless::{Events, Usb, bridge::Bridge, vbus::StartupVbus};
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
    #[cfg(any(feature = "half-probe", feature = "half-capture"))]
    let mut p = p;

    interrupt::USBD.set_priority(Priority::P2);
    let detector = power::init(Irqs);
    #[cfg(all(feature = "half-capture", not(feature = "half-probe")))]
    {
        let vbus = StartupVbus::new(detector, &power::PULLUP_REMOVED, power::live_power);
        half_probe::capture(
            usb::Driver::new(p.USBD.reborrow(), Irqs, vbus),
            p.TWISPI0,
            p.P0_04,
            p.P0_05,
            p.P0_28.reborrow(),
            p.P0_29.reborrow(),
        )
        .await;
        Timer::after_millis(250).await;
    }
    let vbus = StartupVbus::new(detector, &power::PULLUP_REMOVED, power::live_power);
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
    #[cfg(any(feature = "settings-diagnostics", feature = "n2-reboot"))]
    #[cfg_attr(not(feature = "settings-diagnostics"), allow(unused_mut))]
    let mut flash = embassy_nrf::nvmc::Nvmc::new(p.NVMC);
    #[cfg(feature = "settings-diagnostics")]
    usb.platform.inspect_settings_pages(&mut flash);
    #[cfg(feature = "n2-reboot")]
    usb.platform.enable_n2_reboot(flash);
    #[cfg(feature = "half-probe")]
    {
        usb.platform.half_report = Some(
            half_probe::run(
                p.TWISPI0,
                p.P0_04,
                p.P0_05,
                p.P0_28.reborrow(),
                p.P0_29.reborrow(),
            )
            .await,
        );
    }
    let bridge = Bridge::new(&events);
    let reset_one = Input::new(p.P0_28, Pull::None);
    let reset_two = Input::new(p.P0_29, Pull::None);
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    #[cfg(feature = "spi-diagnostics")]
    dygma_split_link::diagnostics::clock(
        pac::CLOCK.lfclksrc().read().0,
        pac::CLOCK.lfclksrccopy().read().0,
        pac::CLOCK.lfclkstat().read().0,
        pac::CLOCK.lfclkrun().read().status(),
        u16::from(reset_one.is_high()) | u16::from(reset_two.is_high()) << 1,
    );
    let now_ms = || Instant::now().as_millis() as u32;
    let mut timer = None::<Timer>;
    let housekeeping = |cx: &mut Context<'_>, service: &mut dyn FnMut()| {
        while timer
            .as_mut()
            .is_none_or(|delay| Pin::new(delay).poll(cx).is_ready())
        {
            #[cfg(feature = "spi-diagnostics")]
            for (port, regs, reset) in [
                (
                    dygma_split_link::wired::Port::One,
                    pac::SPIS1,
                    reset_one.is_high(),
                ),
                (
                    dygma_split_link::wired::Port::Two,
                    pac::SPIS2,
                    reset_two.is_high(),
                ),
            ] {
                dygma_split_link::diagnostics::port(port).sample(
                    regs.semstat().read().0 as u16
                        | (regs.events_acquired().read() as u16) << 2
                        | (regs.events_end().read() as u16) << 3
                        | u16::from(reset) << 4,
                );
            }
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
