use super::*;
use crate::spis;
use core::{pin::Pin, task::Poll};
#[cfg(not(feature = "powered-dock"))]
use dygma_connection::Signals;
use dygma_neuron_wireless::{
    Events, Neuron,
    ble_host::{pairing::Keypad, startup::Resources},
    bluetooth::Endpoint,
    bridge::dock::serve,
};
use dygma_split_link::wired::Port;
use embassy_nrf::{
    gpio::{Input, Pull},
    nvmc::Nvmc,
};
use embassy_time::Timer;

include!("dock_power.rs");

#[cfg(all(feature = "dock-trace", not(feature = "powered-dock")))]
fn pins() -> u8 {
    b'0' + ((pac::P0.in_().read().0 >> 28) & 3) as u8
}

#[cfg(feature = "dock-trace")]
pub(super) fn status(keypad: &Keypad) -> [u8; 3] {
    keypad.dock_trace(dygma_neuron_wireless::bridge::dock::progress())
}

#[cfg(feature = "dock-power-trace")]
pub async fn probe(mut p: Peripherals) -> ! {
    let one = Input::new(p.P0_28.reborrow(), Pull::None);
    let two = Input::new(p.P0_29.reborrow(), Pull::None);
    Timer::after_millis(600).await;
    let usb = pac::POWER.usbregstatus().read().vbusdetect();
    let mode = Mode::Ble;
    let outcome = preflight(usb).and_then(|_| {
        deadline(mode);
        let core = cortex_m::Peripherals::take().ok_or((Stage::RESOURCES, 4, 0))?;
        s140::power_trace(
            s140::resources!(p),
            &core.NVIC,
            usb,
            [one.is_high(), two.is_high()],
        )
    });
    let (stage, result, detail) = match outcome {
        Ok(detail) => (Stage::COMPLETE, 0, detail),
        Err(error) => error,
    };
    restart(Mail::Result(Report {
        mode,
        stage,
        result,
        detail,
    }))
}

fn now() -> u32 {
    Instant::now().as_millis() as u32
}

#[cfg(feature = "powered-dock")]
pub async fn powered(mut p: Peripherals, events: &mut Events) -> ! {
    let one = Input::new(p.P0_28.reborrow(), Pull::None);
    let two = Input::new(p.P0_29.reborrow(), Pull::None);
    Timer::after_millis(100).await;
    if one.is_high() || !two.is_high() {
        SCB::sys_reset()
    }
    drop((one, two));
    enter(p, Port::Two, events).await
}

#[cfg(not(feature = "powered-dock"))]
pub async fn startup(
    mut p: Peripherals,
    #[cfg(feature = "ble-config")] events: &mut Events,
) -> Peripherals {
    if pac::POWER.usbregstatus().read().vbusdetect() {
        return p;
    }
    let port = {
        let one = Input::new(p.P0_28.reborrow(), Pull::None);
        let two = Input::new(p.P0_29.reborrow(), Pull::None);
        let mut startup = dygma_neuron_wireless::bridge::dock::Startup::default();
        loop {
            if pac::POWER.usbregstatus().read().vbusdetect() {
                break None;
            }
            let signals = Signals {
                wireless_board: true,
                vbus: Some(false),
                connectors: [one.is_high(), two.is_high()],
                ..Default::default()
            };
            if let Some(port) = startup.sample(now(), signals) {
                break Some(port);
            }
            #[cfg(feature = "dock-trace")]
            if now() >= 5000 && preflight(false).is_ok() {
                deadline(Mode::Bluetooth);
                let core = cortex_m::Peripherals::take().unwrap();
                let _ = s140::trace(s140::resources!(p), &core.NVIC, [pins(), b'X', b'X']);
                SCB::sys_reset()
            }
            Timer::after_millis(10).await;
        }
    };
    let Some(port) = port else { return p };
    enter(
        p,
        port,
        #[cfg(feature = "ble-config")]
        events,
    )
    .await
}

async fn enter(
    p: Peripherals,
    port: Port,
    #[cfg(feature = "ble-config")] events: &mut Events,
) -> ! {
    let mode = Mode::Bluetooth;
    let (stage, result, detail) = match run(
        p,
        port,
        #[cfg(feature = "ble-config")]
        events,
    )
    .await
    {
        Ok(detail) => (Stage::COMPLETE, 0, detail),
        Err(error) => error,
    };
    restart(Mail::Result(Report {
        mode,
        stage,
        result,
        detail,
    }))
}

async fn run(
    mut p: Peripherals,
    port: Port,
    #[cfg(feature = "ble-config")] events: &mut Events,
) -> Trial {
    preflight(cfg!(feature = "powered-dock"))?;
    s140::DOCKED.store(true, Ordering::Release);
    s140::DEVICES.store(true, Ordering::Release);
    s140::CONTINUOUS.store(true, Ordering::Release);
    s140::PAIRING.store(true, Ordering::Release);
    deadline(Mode::Bluetooth);
    #[cfg(not(feature = "ble-config"))]
    let events = &mut Events::new();
    if !Neuron::load_bluetooth(events, &mut Nvmc::new(p.NVMC.reborrow())) {
        return Err((Stage::SETTINGS, 2, 0));
    }
    let endpoint = Endpoint::new(events);
    let events = endpoint.events();
    let keypad = Keypad::docked();
    let _one = Input::new(p.P0_28, Pull::None);
    let _two = Input::new(p.P0_29, Pull::None);
    let socket = match port {
        Port::One => spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20),
        Port::Two => spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11),
    };
    interrupt::TWISPI1.set_priority(Priority::P5);
    interrupt::SPI2.set_priority(Priority::P5);
    let mut timer: Option<Timer> = None;
    let mut last = now().wrapping_sub(10);
    let split = serve(socket, endpoint.events(), &keypad, now, |cx| {
        if timer
            .as_mut()
            .is_some_and(|t| Pin::new(t).poll(cx).is_pending())
        {
            return None;
        }
        let mut next = Timer::after_millis(1);
        if Pin::new(&mut next).poll(cx).is_ready() {
            cx.waker().wake_by_ref();
        }
        timer = Some(next);
        crate::led::show(keypad.connected(), events.battery_low());
        let check = now().wrapping_sub(last) >= 10;
        if check {
            last = now();
        }
        Some(
            check
                && dock_vbus(|| pac::POWER.usbregstatus().read().vbusdetect())
                    != Ok(cfg!(feature = "powered-dock")),
        )
    });
    let mut split = core::pin::pin!(split);
    let mut stopped = false;
    let mut radio = core::pin::pin!(devices(s140::resources!(p), endpoint, &keypad));
    core::future::poll_fn(|cx| {
        if !stopped && let Poll::Ready(()) = split.as_mut().poll(cx) {
            stopped = true;
        }
        radio.as_mut().poll(cx)
    })
    .await
}
