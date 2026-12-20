use crate::{connection::rf::Pair, rf_resources::Reservation};
use core::{
    cell::RefCell,
    sync::atomic::{AtomicU8, Ordering},
};
use cortex_m::interrupt::{Mutex, free};
use dygma_protocol::Side;
use dygma_rf_gateway::Host;

static CHANNELS: Mutex<RefCell<Option<Reservation>>> = Mutex::new(RefCell::new(None));
static LINKS: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];
const ONLINE: u8 = 1;
const LOST: u8 = 2;

pub struct NeuronHost;

impl NeuronHost {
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

    pub fn service(
        pair: &mut Pair,
        radio: &mut dygma_rf_gateway::Radio<'_>,
    ) -> [Result<(), u32>; 2] {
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
