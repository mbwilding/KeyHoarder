#![no_std]
#![no_main]

mod critical;
#[cfg(any(feature = "half-probe", feature = "half-capture"))]
#[cfg_attr(feature = "rf-runtime", allow(dead_code))]
mod half_probe;
mod power;
#[cfg(feature = "radio-trial")]
mod radio_trial;
mod spis;

use core::{panic::PanicInfo, pin::Pin, task::Context};
use dygma_neuron_wireless::{Events, Usb, bridge::Bridge, vbus::StartupVbus};
use embassy_executor::Spawner;
#[cfg(not(feature = "half-recovery"))]
use embassy_futures::join::join;
#[cfg(not(feature = "half-recovery"))]
use embassy_nrf::gpio::{Input, Pull};
use embassy_nrf::{
    bind_interrupts,
    config::{Config, Debug, HfclkSource},
    interrupt::{self, InterruptExt, Priority},
    pac, peripherals, usb,
};
use embassy_time::{Instant, Timer};

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<peripherals::USBD>;
    CLOCK_POWER => power::InterruptHandler;
});

// Matches the stock green level: high for 20 of 2,500 ticks at 125 kHz.
fn light_status_led() {
    use core::sync::atomic::AtomicU16;
    const GREEN: usize = 10;
    static LOW_TICKS: AtomicU16 = AtomicU16::new(2480);
    if pac::UICR.nfcpins().read().protect() != pac::uicr::vals::Protect::Disabled {
        return;
    }
    pac::P0.outclr().write(|w| w.set_pin(GREEN, true));
    pac::P0.pin_cnf(GREEN).write(|w| {
        w.set_dir(pac::gpio::vals::Dir::Output);
        w.set_input(pac::gpio::vals::Input::Disconnect);
    });
    let pwm = pac::PWM1;
    pwm.psel().out(0).write(|w| w.0 = GREEN as u32);
    pwm.enable().write(|w| w.set_enable(true));
    pwm.prescaler()
        .write(|w| w.set_prescaler(pac::pwm::vals::Prescaler::Div128));
    pwm.countertop().write(|w| w.set_countertop(2500));
    let sequence = pwm.dma().seq(0);
    sequence.ptr().write_value(LOW_TICKS.as_ptr() as u32);
    sequence.maxcnt().write(|w| w.0 = 1);
    pwm.tasks_dma().seq(0).start().write_value(1);
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut config = Config::default();
    config.debug = Debug::NotConfigured;
    config.hfclk_source = HfclkSource::ExternalXtal;
    config.time_interrupt_priority = Priority::P6;
    let p = embassy_nrf::init(config);
    light_status_led();
    #[cfg(feature = "rf-typing-trial")]
    let events = Events::new();
    #[cfg(feature = "radio-trial")]
    #[cfg(all(
        feature = "ble-config",
        feature = "first-save",
        not(feature = "rf-typing-trial"),
        feature = "radio-trial"
    ))]
    let mut events = Events::new();
    #[cfg(feature = "radio-trial")]
    let report = match radio_trial::take() {
        Some(radio_trial::Mail::Run(mode)) => {
            radio_trial::run(
                mode,
                p,
                #[cfg(feature = "rf-typing-trial")]
                &events,
                #[cfg(all(
                    feature = "ble-config",
                    feature = "first-save",
                    not(feature = "rf-typing-trial"),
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
    #[cfg(feature = "dock-power-trace")]
    if report.is_none() {
        radio_trial::dock::probe(p).await;
    }
    #[cfg(all(feature = "dock-runtime", not(feature = "powered-dock")))]
    let p = if report.is_none()
        || (cfg!(feature = "dock-power-trace")
            && report.is_some_and(|r| r.mode == dygma_device::defy::trial::Mode::Ble))
    {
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
        && pac::POWER.usbregstatus().read().vbusdetect()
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
    #[cfg(not(any(
        feature = "rf-typing-trial",
        all(
            feature = "ble-config",
            feature = "first-save",
            not(feature = "rf-typing-trial"),
            feature = "radio-trial"
        )
    )))]
    let events = Events::new();
    #[cfg(feature = "radio-trial")]
    events.maintenance.radio_status.set(report);
    {
        let vbus = StartupVbus::new(detector, &power::PULLUP_REMOVED, power::live_power);
        #[cfg(feature = "half-recovery")]
        let driver = usb::Driver::new(p.USBD.reborrow(), Irqs, vbus);
        #[cfg(not(feature = "half-recovery"))]
        let driver = usb::Driver::new(p.USBD, Irqs, vbus);
        let device_id = [pac::FICR.deviceid(0).read(), pac::FICR.deviceid(1).read()];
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
        #[cfg(all(feature = "half-recovery", feature = "spi-diagnostics"))]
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
                    events.sample_vbus(pac::POWER.usbregstatus().read().vbusdetect());
                    bridge.tick_with_service(now_ms(), high, service);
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
                || {
                    (
                        pac::POWER.usbregstatus().read().vbusdetect(),
                        connectors.get(),
                    )
                },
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
        if let Some(mode) = events.maintenance.radio_requested() {
            if mode != dygma_device::defy::trial::Mode::Bluetooth {
                Timer::after_millis(250).await;
            }
            radio_trial::restart(radio_trial::Mail::Run(mode));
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
                async move {
                    #[cfg(feature = "n2-reboot")]
                    {
                        use dygma_neuron_wireless::{Neuron, Platform};
                        let mut controller = Neuron::default();
                        controller.enable_n2_reboot(embassy_nrf::nvmc::Nvmc::new(p.NVMC));
                        controller.enter_loader().await;
                    }
                },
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
    #[cfg(feature = "rf-typing-trial")]
    cortex_m::peripheral::SCB::sys_reset();
    #[cfg(not(feature = "rf-typing-trial"))]
    {
        #[cfg(feature = "radio-trial")]
        radio_trial::abort_pair(0xffff_ff01, 0);
        loop {
            cortex_m::asm::wfe();
        }
    }
}
