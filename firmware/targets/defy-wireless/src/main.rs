#![no_std]
#![no_main]

mod critical;
#[cfg(any(feature = "half-probe", feature = "half-capture"))]
#[cfg_attr(feature = "rf-runtime", allow(dead_code))]
mod half_probe;
#[path = "../../../boards/neuron-wireless/led.rs"]
mod led;
#[path = "../../../boards/neuron-wireless/power/mod.rs"]
mod power;
#[cfg(feature = "radio-trial")]
mod radio_trial;
#[path = "../../../boards/neuron-wireless/spis.rs"]
mod spis;

use core::{panic::PanicInfo, pin::Pin, task::Context};
use dygma_neuron_wireless::{Events, Usb, bridge::Bridge, vbus::StartupVbus};
#[cfg(feature = "half-recovery")]
use dygma_split_link::maintenance::DefyMaintenance;
use embassy_executor::Spawner;
#[cfg(not(feature = "half-recovery"))]
use embassy_futures::join::join;
#[cfg(not(feature = "half-recovery"))]
use embassy_nrf::gpio::{Input, Pull};
use embassy_nrf::{
    bind_interrupts,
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
    let config = mcu_nrf52::config();
    let p = embassy_nrf::init(config);
    led::start();
    #[cfg(all(
        feature = "ble-config",
        feature = "first-save",
        feature = "radio-trial"
    ))]
    let mut events = Events::new();
    #[cfg(feature = "radio-trial")]
    #[cfg_attr(not(feature = "rf-controller"), allow(unused_variables))]
    let report = match radio_trial::take() {
        Some(mail @ (radio_trial::Mail::Run(_) | radio_trial::Mail::Bluetooth(_))) => {
            let (mode, action) = match mail {
                radio_trial::Mail::Run(mode) => (mode, 0),
                radio_trial::Mail::Bluetooth(action) => {
                    (dygma_device::defy::trial::Mode::Bluetooth, action)
                }
                _ => unreachable!(),
            };
            radio_trial::run(
                mode,
                action,
                p,
                #[cfg(all(
                    feature = "ble-config",
                    feature = "first-save",
                    feature = "radio-trial"
                ))]
                &mut events,
            )
            .await
        }
        #[cfg(feature = "powered-dock")]
        Some(radio_trial::Mail::Dock) => radio_trial::dock::powered(p, &mut events).await,
        #[cfg(not(feature = "powered-dock"))]
        Some(radio_trial::Mail::Dock) => None,
        Some(radio_trial::Mail::Result(report)) => Some(report),
        None => None,
    };
    #[cfg(all(feature = "dock-runtime", not(feature = "powered-dock")))]
    let p = if report.is_none() {
        radio_trial::dock::startup(
            p,
            #[cfg(feature = "ble-config")]
            &mut events,
        )
        .await
    } else {
        p
    };
    #[cfg(any(feature = "half-probe", feature = "half-capture"))]
    let mut p = p;

    #[cfg(feature = "rf-controller")]
    let mut api = if report.is_none_or(|r| r.mode != dygma_device::defy::trial::Mode::Rf)
        && mcu_nrf52::usb_powered()
    {
        Some(
            radio_trial::preflight(
                #[cfg(feature = "dock-runtime")]
                true,
            )
            .unwrap_or_else(rf_failed),
        )
    } else {
        None
    };
    interrupt::USBD.set_priority(Priority::P2);
    let detector = power::init(Irqs);
    #[cfg(all(
        feature = "half-capture",
        not(any(feature = "half-probe", feature = "half-recovery"))
    ))]
    {
        let vbus = StartupVbus::new(detector, &power::PULLUP_REMOVED, power::live_power);
        half_probe::capture(
            usb::Driver::new(p.USBD.reborrow(), Irqs, vbus),
            p.TWISPI0,
            p.P0_04,
            p.P0_05,
            (p.P0_28.reborrow(), p.P0_29.reborrow()),
        )
        .await;
        Timer::after_millis(250).await;
    }
    #[cfg(not(all(
        feature = "ble-config",
        feature = "first-save",
        feature = "radio-trial"
    )))]
    let events = Events::new();
    {
        let vbus = StartupVbus::new(detector, &power::PULLUP_REMOVED, power::live_power);
        #[cfg(feature = "half-recovery")]
        let driver = usb::Driver::new(p.USBD.reborrow(), Irqs, vbus);
        #[cfg(not(feature = "half-recovery"))]
        let driver = usb::Driver::new(p.USBD, Irqs, vbus);
        let device_id = mcu_nrf52::device_id();
        let mut usb = Usb::new(device_id, &events, &power::Session);
        let info = pac::FICR.info();
        usb.chip_info = Some([
            info.part().read().0,
            info.variant().read().0,
            info.package().read().0,
            info.ram().read().0,
            info.flash().read().0,
        ]);
        #[cfg(all(feature = "radio-trial", feature = "first-save"))]
        {
            let mut store = dygma_neuron_wireless::ble_host::bonds::Bonds::blank();
            if let Ok(Ok(())) = dygma_neuron_wireless::BondFlash::load_into(
                embassy_nrf::nvmc::Nvmc::new(p.NVMC.reborrow()),
                &mut store,
                true,
            )
            .await
            {
                events.maintenance.bluetooth_slots.set(store.occupied());
            }
        }
        #[cfg(any(feature = "settings-diagnostics", feature = "n2-reboot"))]
        #[cfg_attr(not(feature = "settings-diagnostics"), allow(unused_mut))]
        let mut flash = embassy_nrf::nvmc::Nvmc::new({
            #[cfg(feature = "half-recovery")]
            let nvmc = p.NVMC.reborrow();
            #[cfg(not(feature = "half-recovery"))]
            let nvmc = p.NVMC;
            nvmc
        });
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
        #[cfg(not(feature = "half-recovery"))]
        let (reset_one, reset_two) = (
            Input::new(p.P0_28, Pull::None),
            Input::new(p.P0_29, Pull::None),
        );
        #[cfg(not(feature = "half-recovery"))]
        let levels = || [reset_one.is_high(), reset_two.is_high()];
        #[cfg(feature = "half-recovery")]
        let mut lines = half_probe::Lines::new(p.P0_28.reborrow(), p.P0_29.reborrow());
        #[cfg(feature = "half-recovery")]
        let mut restart = dygma_neuron_wireless::recovery::HalfRestart::default();
        #[cfg(all(
            feature = "half-recovery",
            any(feature = "spi-diagnostics", feature = "rf-controller")
        ))]
        let levels = || lines.levels();
        let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
        let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
        #[cfg(feature = "spi-diagnostics")]
        dygma_split_link::diagnostics::clock(
            pac::CLOCK.lfclksrc().read().0,
            pac::CLOCK.lfclksrccopy().read().0,
            pac::CLOCK.lfclkstat().read().0,
            pac::CLOCK.lfclkrun().read().status(),
            u16::from(levels()[0]) | u16::from(levels()[1]) << 1,
        );
        let now_ms = || Instant::now().as_millis() as u32;
        let mut timer = None::<Timer>;
        #[cfg(feature = "rf-controller")]
        let connectors = core::cell::Cell::new(levels());
        #[cfg(feature = "powered-dock")]
        let wired = core::cell::Cell::new(false);
        #[cfg(feature = "powered-dock")]
        let mut enter_dock = false;
        let split = async {
            #[cfg(feature = "powered-dock")]
            if report.is_none() {
                use dygma_neuron_wireless::bridge::dock::{PoweredDock, StartupRoute};
                let mut dock = PoweredDock::default();
                loop {
                    let pins = lines.levels();
                    connectors.set(pins);
                    match dock.sample(
                        now_ms(),
                        pins,
                        events.maintenance.host_seen() || events.online(),
                    ) {
                        StartupRoute::Wired => break,
                        StartupRoute::Wait => Timer::after_millis(5).await,
                        StartupRoute::Dock => {
                            enter_dock = true;
                            events.maintenance.stop_for_dock();
                            core::future::pending::<()>().await;
                        }
                    }
                }
            }
            #[cfg(feature = "powered-dock")]
            wired.set(true);
            let mut light = led::StatusLight::default();
            let housekeeping = |cx: &mut Context<'_>, service: &mut dyn FnMut()| {
                while timer
                    .as_mut()
                    .is_none_or(|delay| Pin::new(delay).poll(cx).is_ready())
                {
                    #[cfg(feature = "half-recovery")]
                    let high = {
                        if restart.tick(
                            &mut lines,
                            now_ms(),
                            events.maintenance.take_half_restart(),
                        ) {
                            bridge.disconnect_halves();
                        }
                        lines.levels()
                    };
                    #[cfg(not(feature = "half-recovery"))]
                    let high = levels();
                    #[cfg(feature = "spi-diagnostics")]
                    for (port, regs, reset) in [
                        (dygma_split_link::wired::Port::One, pac::SPIS1, high[0]),
                        (dygma_split_link::wired::Port::Two, pac::SPIS2, high[1]),
                    ] {
                        dygma_split_link::diagnostics::port(port).sample(
                            regs.semstat().read().0 as u16
                                | (regs.events_acquired().read() as u16) << 2
                                | (regs.events_end().read() as u16) << 3
                                | u16::from(reset) << 4,
                        );
                    }
                    #[cfg(feature = "rf-controller")]
                    connectors.set(high);
                    events.sample_vbus(mcu_nrf52::usb_powered());
                    let now = now_ms();
                    bridge.tick_with_service(now, high, service);
                    led::show(light.levels(now, true, &events));
                    timer = Some(Timer::after_millis(1));
                }
            };
            bridge
                .run_with_housekeeping(one, two, now_ms, housekeeping)
                .await
        };
        #[cfg(not(feature = "half-recovery"))]
        join(split, usb.run(driver)).await;
        #[cfg(feature = "half-recovery")]
        let io = embassy_futures::select::select(split, usb.run(driver));
        #[cfg(all(feature = "half-recovery", not(feature = "rf-controller")))]
        io.await;
        #[cfg(feature = "rf-controller")]
        if let Some(api) = api.as_mut() {
            dygma_neuron_wireless::rf_session::start_when_ready(
                &events,
                || {
                    #[cfg(feature = "powered-dock")]
                    return wired.get();
                    #[cfg(not(feature = "powered-dock"))]
                    true
                },
                || {
                    let reservation = dygma_neuron_wireless::rf_resources::Reservation::reserve(
                        p.RADIO,
                        p.TIMER3,
                        p.EGU5,
                        [p.PPI_CH0.into(), p.PPI_CH1.into(), p.PPI_CH2.into()],
                    );
                    radio_trial::start_rf(api, reservation)
                },
                || Instant::now().as_micros(),
                || (mcu_nrf52::usb_powered(), connectors.get()),
                || Timer::after_millis(1),
                core::pin::pin!(io),
            )
            .await
            .unwrap_or_else(rf_failed);
        } else {
            io.await;
        }
        #[cfg(feature = "powered-dock")]
        if enter_dock {
            radio_trial::restart(radio_trial::Mail::Dock);
        }
    }
    #[cfg(feature = "half-recovery")]
    {
        #[cfg(feature = "radio-trial")]
        if events.maintenance.bluetooth_requested() {
            radio_trial::restart(radio_trial::Mail::Bluetooth(
                events.maintenance.bluetooth_action.get(),
            ));
        }
        Timer::after_millis(250).await;
        #[cfg(not(feature = "rf-runtime"))]
        if let Some(target) = events.maintenance.recovery_requested() {
            let vbus = StartupVbus::new(detector, &power::PULLUP_REMOVED, power::live_power);
            half_probe::capture(
                usb::Driver::new(p.USBD, Irqs, vbus),
                p.TWISPI0,
                p.P0_04,
                p.P0_05,
                (p.P0_28, p.P0_29),
                target,
            )
            .await;
            Timer::after_millis(250).await;
        }
        cortex_m::peripheral::SCB::sys_reset();
    }
}

#[cfg(feature = "rf-controller")]
fn rf_failed<T>((stage, result, detail): (dygma_device::defy::trial::Stage, u32, u32)) -> T {
    use dygma_device::defy::trial::{Mode, Report};
    radio_trial::restart(radio_trial::Mail::Result(Report {
        mode: Mode::Rf,
        stage,
        result,
        detail,
    }))
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    #[cfg(feature = "radio-trial")]
    radio_trial::abort_pair(0xffff_ff01, 0);
    loop {
        cortex_m::asm::wfe();
    }
}
