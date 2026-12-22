use crate::{
    connection::{
        Action, Selector, Signals,
        rf::{Pair, Release, Turn},
    },
    rf_resources::Reservation,
};
use core::{
    cell::RefCell,
    sync::atomic::{AtomicU8, Ordering},
};
use cortex_m::interrupt::{Mutex, free};
use dygma_protocol::Side;
use dygma_rf_gateway::{Host, Radio, Stopping};

static CHANNELS: Mutex<RefCell<Option<Reservation>>> = Mutex::new(RefCell::new(None));
static LINKS: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];
const ONLINE: u8 = 1;
const LOST: u8 = 2;

pub struct NeuronHost {
    pair: Pair,
}

impl Default for NeuronHost {
    fn default() -> Self {
        Self {
            pair: Pair::new(Release::LatchedLoss),
        }
    }
}

#[must_use]
pub enum Service<'a> {
    Running {
        radio: Radio<'a>,
        links: [Result<(), u32>; 2],
        turn: Turn,
    },
    Reset(Result<Stopping<'a>, u32>),
}

impl NeuronHost {
    pub fn online(side: Side) -> bool {
        LINKS[usize::from(side == Side::Right)].load(Ordering::Acquire) & ONLINE != 0
    }

    pub fn reserve(reservation: Reservation) -> bool {
        free(|cs| {
            let mut slot = CHANNELS.borrow(cs).borrow_mut();
            if slot.is_some() {
                return false;
            }
            *slot = Some(reservation);
            true
        })
    }

    pub fn stop<'a>(
        &mut self,
        events: &crate::Events,
        radio: Radio<'a>,
    ) -> Result<Stopping<'a>, u32> {
        self.pair.disconnect(events, Self::millis());
        radio.stop()
    }

    pub fn drive<'a>(
        &mut self,
        events: &crate::Events,
        selector: &mut Selector,
        mut radio: Radio<'a>,
        vbus: bool,
        connectors: [bool; 2],
        pairing_pressed: bool,
    ) -> Service<'a> {
        let pair = &mut self.pair;
        let links = Self::service(pair, &mut radio);
        let turn = pair.step(
            events,
            selector,
            embassy_time::Instant::now().as_micros(),
            Signals {
                rf_started: true,
                wireless_board: true,
                usb_ready: events.online(),
                vbus: Some(vbus),
                connectors,
                pairing_pressed,
                ..Default::default()
            },
        );
        match turn.effects.action {
            Some(Action::Reset) => return Service::Reset(radio.stop()),
            Some(Action::StartBleAndClearForce) => return Service::Reset(self.stop(events, radio)),
            _ => (),
        }
        pair.drain_telemetry(events, 15);
        pair.poll_lighting(events);
        Service::Running { radio, links, turn }
    }

    fn service(pair: &mut Pair, radio: &mut dygma_rf_gateway::Radio<'_>) -> [Result<(), u32>; 2] {
        radio.poll();
        [Side::Left, Side::Right].map(|side| {
            let link = &LINKS[usize::from(side == Side::Right)];

            let flags = link.fetch_and(ONLINE, Ordering::AcqRel);
            let pipe = pair.pipe(side);
            if flags & LOST != 0 {
                pipe.set_online(false);
            }
            pipe.set_online(flags & ONLINE != 0);
            pipe.service(radio).map(|_| ())
        })
    }
}

impl Host for NeuronHost {
    fn millis() -> u32 {
        embassy_time::Instant::now().as_millis() as u32
    }

    fn allocate() -> Option<u8> {
        free(|cs| CHANNELS.borrow(cs).borrow_mut().as_mut()?.allocate())
    }

    fn channels_ready() -> bool {
        free(|cs| {
            CHANNELS
                .borrow(cs)
                .borrow()
                .as_ref()
                .is_some_and(Reservation::ready)
        })
    }

    fn connection(side: Side, online: bool) {
        let link = &LINKS[usize::from(side == Side::Right)];
        if online {
            link.fetch_or(ONLINE, Ordering::Release);
        } else {
            link.store(LOST, Ordering::Release);
        }
    }
}
