mod flash;
mod host;
mod timeslot;

use super::{Cell, Duration, Link, Local, Ticker, now};
use crate::Matrix;
use core::ptr;
use corne::{
    Corne,
    controls::{Picker, Shortcut, THUMBS},
};
use cortex_m::peripheral::SCB;
use embassy_futures::select::{Either, select};
use embassy_nrf::{Peri, pac, peripherals};
use embassy_time::Timer;
use embedded_storage_async::nor_flash::NorFlash;
use keyboard_bluetooth::menu::Choice;
use mcu_nrf52::usb_powered;
use split_matrix::Columns;
use usb_composite::{Events, bluetooth::Endpoint};

const MENU: u8 = 0x4d;
const RETRY: u8 = 0x52;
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

pub(super) fn menu_on_reset() -> ! {
    pac::POWER.gpregret2().write(|w| w.set_gpregret(MENU));
    SCB::sys_reset()
}

pub(super) struct Selection {
    store: Bonds,
    slot: u8,
}

pub(super) async fn start<const N: usize>(
    local: &Local,
    flash: &mut impl NorFlash,
) -> Option<Selection> {
    let request = pac::POWER.gpregret2().read().gpregret();
    if matches!(request, MENU | RETRY | FAILED) {
        pac::POWER.gpregret2().write(|w| w.set_gpregret(0));
    }
    let rows = || local.rows.get().map(|r| Corne::<N>::join(r, 0));
    let menu = request == MENU || rows() == THUMBS;
    let mut powered = usb_powered();
    if !menu && powered && request != RETRY {
        return None;
    }
    let Ok(mut store) = Bonds::load(flash).await else {
        while !usb_powered() {
            Timer::after_millis(20).await;
        }
        return None;
    };
    if !menu && request != FAILED && store.peer().is_some() {
        return Some(Selection {
            slot: store.selected(),
            store,
        });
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
            Some(Choice::Pair(slot)) => return Some(Selection { store, slot }),
            Some(Choice::Reconnect(slot)) => {
                return Some(Selection {
                    store: store.select(flash, slot).await.ok()?,
                    slot,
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
        (0x01, [0; 3]),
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
    let endpoint = Endpoint::new(events);
    let events = endpoint.events();
    #[cfg(feature = "nice-view")]
    let rssi = Cell::new(None);
    let keys = Cell::new([0u16; 4]);
    let mut matrix = Matrix::<N>::default();
    let mut shortcut = Shortcut::default();
    let mut ticker = Ticker::every(Duration::from_millis(1));
    let scan = async {
        let mut request = None;
        let mut ready = false;
        loop {
            let mut event = 0u32;
            while svc::<0x4b>(output(&mut event), 0, 0, 0).is_ok() {
                match event {
                    2 | 3 => flash::complete(event == 2),
                    4 | 5 | 7 if timeslot::finished(event) => {
                        if let Some(poll) = request.take()
                            && event == 7
                            && let Some(reply) = timeslot::reply()
                            && let Some(rows) = link.read(&poll, &reply)
                        {
                            matrix.receive_remote(now(), rows);
                        }
                    }
                    6 | 8 => return 0,
                    _ => (),
                }
            }
            if request.is_none() && !flash::active() {
                let poll = link.poll();
                if timeslot::request(&poll).is_ok() {
                    request = Some(poll);
                }
            }
            let now = now();
            let rows = matrix.sample(now, local.rows.get());
            keys.set(rows);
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
            local.view.set(nice_view::View::Host(events.status(
                keyboard_links::Host::Bluetooth {
                    slot,
                    rssi_dbm: rssi.get(),
                },
            )));
            if !events.online() && shortcut.pressed(rows, now) {
                return MENU;
            }
            if events.online() {
                ready |= rows == [0; 4];
                events.tick(now);
                if ready {
                    events.scan_rows(rows, &mut || {});
                    if events.keyboard.borrow_mut().take_pairing_request() {
                        return MENU;
                    }
                }
            }
            ticker.next().await;
        }
    };
    let reason = match select(
        scan,
        host::serve(
            endpoint,
            &keys,
            &mut store,
            slot,
            settings,
            storage,
            #[cfg(feature = "nice-view")]
            &rssi,
        ),
    )
    .await
    {
        Either::First(reason) => reason,
        Either::Second(result) => {
            Timer::after_millis(1000).await;
            if result.is_ok() || store.peer_at(usize::from(slot)).is_some() {
                RETRY
            } else {
                0
            }
        }
    };
    flash::finish().await;
    restart(reason)
}
