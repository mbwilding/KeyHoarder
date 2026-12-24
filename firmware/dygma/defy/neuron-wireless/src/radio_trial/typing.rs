use super::Trial;
use crate::{Irqs, power, spis};
use core::{pin::Pin, task::Context};
use dygma_neuron_wireless::{Events, Usb, bridge::Bridge, rf_session, vbus::StartupVbus};
use dygma_rf_gateway::Radio;
use embassy_futures::select::select;
use embassy_nrf::{
    Peri,
    interrupt::{self, InterruptExt, Priority},
    pac,
    peripherals::{NVMC, USBD},
    usb,
};
use embassy_time::{Instant, Timer};

pub(super) async fn run(
    events: &Events,
    radio: Radio<'_>,
    usbd: Peri<'static, USBD>,
    nvmc: Peri<'static, NVMC>,
    one: spis::Bus,
    two: spis::Bus,
    levels: impl Fn() -> [bool; 2],
) -> Trial {
    interrupt::USBD.set_priority(Priority::P2);
    let detector = power::init(Irqs);
    let vbus = StartupVbus::new(detector, &power::PULLUP_REMOVED, power::live_power);
    let driver = usb::Driver::new(usbd, Irqs, vbus);
    let device_id = [pac::FICR.deviceid(0).read(), pac::FICR.deviceid(1).read()];
    let mut usb = Usb::new(device_id, events, &power::Session);
    let mut flash = embassy_nrf::nvmc::Nvmc::new(nvmc);
    usb.platform.inspect_settings_pages(&mut flash);
    usb.platform.enable_n2_reboot(flash);
    let bridge = Bridge::new(events);
    let now = || Instant::now().as_millis() as u32;
    let mut timer = None::<Timer>;
    let housekeeping = |cx: &mut Context<'_>, service: &mut dyn FnMut()| {
        while timer
            .as_mut()
            .is_none_or(|delay| Pin::new(delay).poll(cx).is_ready())
        {
            bridge.tick_with_service(now(), levels(), service);
            timer = Some(Timer::after_millis(1));
        }
    };
    let split = bridge.run_with_housekeeping(one, two, now, housekeeping);
    let mut settings = keyboard_settings::Configuration::default();
    rf_session::serve::<true, _, _>(
        events,
        radio,
        || Instant::now().as_micros(),
        || (pac::POWER.usbregstatus().read().vbusdetect(), levels()),
        || Timer::after_millis(1),
        core::pin::pin!(select(split, usb.run_keyboard_only(driver, &mut settings))),
    )
    .await
}
