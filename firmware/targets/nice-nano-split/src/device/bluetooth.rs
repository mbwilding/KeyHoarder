mod flash;
mod host;
mod timeslot;

use super::{Duration, Link, Local, Ticker, now};
use crate::Matrix;
use core::cell::Cell;
use core::ptr;
use corne::{
    Corne,
    controls::{Picker, Shortcut, THUMBS},
};
use cortex_m::peripheral::SCB;
use embassy_futures::select::{Either, select};
use embassy_nrf::{Peri, pac, peripherals};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, signal::Signal};
use embassy_time::Timer;
use embedded_storage_async::nor_flash::NorFlash;
use keyboard_bluetooth::{
    menu::Choice,
    slots::{Command, command},
};
use mcu_nrf52::usb_powered;
use split_matrix::Columns;
use usb_composite::{Events, bluetooth::Endpoint};

const MENU: u8 = 0x4d;
const SELECT: u8 = 0x60;
const CLEAR: u8 = 0x68;
const IDLE: u8 = 0x70;
const FAILED: u8 = 0x46;
const BASE: u32 = nice_nano_v2::BONDS;
const _: () = assert!(Bonds::END == nice_nano_v2::PAIRING);
pub(super) fn settings_flash() -> impl NorFlash {
    flash::Flash::settings()
}
type Bonds = keyboard_bluetooth::bonds::Bonds<BASE, 4096>;
type Result<T> = core::result::Result<T, u32>;

fn address<T>(v: &T) -> u32 {
    ptr::from_ref(v) as u32
}
fn output<T>(v: &mut T) -> u32 {
    ptr::from_mut(v) as u32
}

fn svc<const ID: u8>(a: u32, b: u32, c: u32, d: u32) -> Result<()> {
    unsafe { mcu_nrf52::svc::<ID>(a, b, c, d) }
}

pub(super) async fn from_usb(action: u8, flash: &mut impl NorFlash) {
    if let Some(i) = action.checked_sub(5) {
        if let Ok(mut store) = Bonds::load(flash).await {
            let _ = store.clear(flash, i).await;
        }
        return;
    }
    let request = SELECT + action;
    pac::POWER.gpregret2().write(|w| w.set_gpregret(request));
    SCB::sys_reset()
}

pub(super) struct Selection {
    store: Bonds,
    slot: Option<u8>,
}

pub(super) async fn start<const N: usize>(
    local: &Local,
    flash: &mut impl NorFlash,
) -> Option<Selection> {
    let request = pac::POWER.gpregret2().read().gpregret();
    let select = request.checked_sub(SELECT).filter(|&i| i < 5);
    let clear = request.checked_sub(CLEAR).filter(|&i| i < 5);
    if select.is_some() || clear.is_some() || matches!(request, MENU | IDLE | FAILED) {
        pac::POWER.gpregret2().write(|w| w.set_gpregret(0));
    }
    let rows = || local.rows.get().map(|r| Corne::<N>::join(r, 0));
    let menu = request == MENU || (request == 0 && rows() == THUMBS);
    let mut powered = usb_powered();
    if !menu && powered && select.is_none() && clear.is_none() {
        return None;
    }
    let Ok(mut store) = Bonds::load(flash).await else {
        while !usb_powered() {
            Timer::after_millis(20).await;
        }
        return None;
    };
    if let Some(slot) = clear {
        store.clear(flash, slot).await.ok()?;
        if powered {
            return None;
        }
    }
    if !menu {
        let slot = select.or_else(|| {
            (clear.is_none() && !matches!(request, IDLE | FAILED) && store.peer().is_some())
                .then(|| store.selected())
        });
        if let Some(i) = slot
            && store.occupied()[usize::from(i)]
        {
            store.choose(flash, i).await.ok()?;
        }
        return Some(Selection { store, slot });
    }
    let mut picker = Picker::new(now());
    let mut ticker = Ticker::every(Duration::from_millis(2));
    loop {
        let plugged = usb_powered();
        if !powered && plugged {
            return None;
        }
        powered = plugged;
        #[cfg(feature = "nice-view")]
        local.view.set(nice_view::View::Slots(store.occupied()));
        match picker.sample(rows(), store.occupied(), powered, now()) {
            Some(Choice::Forget(slot)) => store.clear(flash, slot).await.ok()?,
            Some(Choice::Pair(slot)) => {
                return Some(Selection {
                    store,
                    slot: Some(slot),
                });
            }
            Some(Choice::Reconnect(slot)) => {
                return Some(Selection {
                    store: store.select(flash, slot).await.ok()?,
                    slot: Some(slot),
                });
            }
            Some(Choice::Exit) => return None,
            None => (),
        }
        ticker.next().await;
    }
}

extern "C" fn fault(_: u32, _: u32, _: u32) -> ! {
    SCB::sys_reset()
}

fn enable() -> Result<()> {
    let read = |at: usize| unsafe { ptr::read_volatile(at as *const u32) };
    if read(0x3010) != 140
        || read(0x3014) != 6_001_001
        || read(0x2000_0000) != 0x1000
        || read(0x2000_0004) != nice_nano_v2::APPLICATION
    {
        return Err(1);
    }
    // Route interrupts through the bootloader's MBR and S140 forwarding chain.
    unsafe { (*SCB::PTR).vtor.write(0) };
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
    mcu_nrf52::enter_softdevice();
    svc::<0x10>(address(&[0u8, 16, 2, 1]), fault as *const () as u32, 0, 0)?;
    let mut ram = nice_nano_v2::RAM;
    for (id, data) in [
        (0x20, [0x10001u32, 6, 0]),
        (0x40, [0x101, 0, 0]),
        (0x23, [1 | (247 << 16), 0, 0]),
        (0x01, [u32::from(keyboard_s140::VENDOR_UUIDS), 0, 0]),
        (0xa1, [0x960, 0, 0]),
        (0xa0, [0; 3]),
    ] {
        svc::<0x69>(id, address(&data), ram, 0)?;
    }
    svc::<0x60>(output(&mut ram), 0, 0, 0)?;
    if ram > nice_nano_v2::RAM {
        return Err(4);
    }
    Ok(())
}

fn restart(request: u8) -> ! {
    if request != 0 {
        let _ = svc::<0x3c>(1, request.into(), 0, 0);
    }
    SCB::sys_reset()
}

pub(super) async fn run<const N: usize>(
    _radio: Peri<'static, peripherals::RADIO>,
    mut link: Link,
    local: &Local,
    events: &mut Events,
    Selection { mut store, slot }: Selection,
    settings: &mut keyboard_settings::Configuration,
    storage: &mut impl usb_composite::Platform,
) -> ! {
    let mut powered = usb_powered();
    pac::POWER.gpregret2().write(|w| w.set_gpregret(FAILED));
    if enable().is_err() || timeslot::open().is_err() {
        Timer::after_secs(1).await;
        SCB::sys_reset();
    }
    let _ = svc::<0x3d>(1, 0xff, 0, 0);
    events.enable_bluetooth_controls();
    let endpoint = Endpoint::new(events);
    let events = endpoint.events();
    #[cfg(feature = "nice-view")]
    let rssi = Cell::new(None);
    let occupied = Cell::new(store.occupied());
    let forget = Signal::<NoopRawMutex, u8>::new();
    let active = slot;
    let slot = active.unwrap_or_else(|| store.selected());
    let mut matrix = Matrix::<N>::default();
    let mut shortcut = Shortcut::default();
    let mut ticker = Ticker::every(Duration::from_millis(1));
    let mut sync = super::left::Poller::new(local);
    let scan = async {
        let mut request: Option<super::left::Request> = None;
        let mut ready = false;
        let mut online = false;
        loop {
            let mut event = 0u32;
            while svc::<0x4b>(output(&mut event), 0, 0, 0).is_ok() {
                match event {
                    2 | 3 => flash::complete(event == 2),
                    4 | 5 | 7 if timeslot::finished(event) => {
                        if let Some(poll) = request.take()
                            && event == 7
                            && let Some(reply) = timeslot::reply()
                            && let Some(rows) = sync.read(&link, &poll, reply.as_slice(), events)
                        {
                            matrix.receive_remote(now(), rows);
                        }
                    }
                    6 | 8 => return 0,
                    _ => (),
                }
            }
            if request.is_none() && !flash::active() {
                let poll = sync.poll(&mut link, local, events);
                if timeslot::request(poll.bytes()).is_ok() {
                    request = Some(poll);
                }
            }
            let now = now();
            let rows = matrix.sample(now, local.rows.get());
            let mut vbus = 0u32;
            if svc::<0x50>(output(&mut vbus), 0, 0, 0).is_ok() {
                if !powered && vbus & 1 != 0 {
                    return 0;
                }
                powered = vbus & 1 != 0;
            }
            events.set_telemetry(
                matrix.telemetry(local.power(powered), keyboard_links::Link::Bluetooth),
            );
            #[cfg(feature = "nice-view")]
            events.screen_host.set(Some((slot, rssi.get())));
            #[cfg(feature = "nice-view")]
            if local.screen.enabled.get() {
                local.view.set(nice_view::View::Wireless {
                    status: events.status(keyboard_links::Host::Bluetooth {
                        slot,
                        rssi_dbm: rssi.get(),
                    }),
                    active: active.is_some(),
                    saved: occupied.get()[usize::from(slot)],
                    usb: powered,
                });
            }
            if !events.online() && shortcut.pressed(rows, now) {
                return MENU;
            }
            if online != events.online() {
                online = events.online();
                ready = false;
            }
            ready |= rows == [0; 4];
            events.tick(now);
            events.scan_rows(if ready { rows } else { [0; 4] }, &mut || {});
            if let Some(request) = events.keyboard.borrow_mut().take_bluetooth() {
                match command(request.action, active, occupied.get()) {
                    Some(Command::Disconnect) => return IDLE,
                    Some(Command::Select(i)) => return SELECT + i,
                    Some(Command::Clear(i)) if active == Some(i) || active.is_none() => {
                        return CLEAR + i;
                    }
                    Some(Command::Clear(i)) => forget.signal(i),
                    None => (),
                }
            }
            ticker.next().await;
        }
    };
    let host = async {
        if active.is_none() {
            core::future::pending::<()>().await;
        }
        host::serve(
            endpoint,
            &mut store,
            slot,
            settings,
            storage,
            &occupied,
            &forget,
            #[cfg(feature = "nice-view")]
            &rssi,
        )
        .await
    };
    let reason = match select(scan, host).await {
        Either::First(reason) => reason,
        Either::Second(_) => {
            Timer::after_millis(500).await;
            if store.peer_at(usize::from(slot)).is_some() {
                SELECT + slot
            } else {
                IDLE
            }
        }
    };
    flash::finish().await;
    restart(reason)
}
