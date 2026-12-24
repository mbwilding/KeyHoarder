use crate::rf_resources::Reservation;
#[cfg(feature = "radio-trial")]
use crate::{connection::rf::Pair, rf_session::Gateway};
use core::{
    cell::RefCell,
    sync::atomic::{AtomicU8, Ordering},
};
use cortex_m::interrupt::{Mutex, free};
use dygma_protocol::Side;
use dygma_rf_gateway::Host;
#[cfg(feature = "radio-trial")]
use dygma_rf_gateway::{Radio, Stopping};

static CHANNELS: Mutex<RefCell<Option<Reservation>>> = Mutex::new(RefCell::new(None));
static LINKS: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];
const ONLINE: u8 = 1;
const LOST: u8 = 2;

pub struct NeuronHost;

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
}

#[cfg(feature = "radio-trial")]
impl<'a> Gateway for Radio<'a> {
    type Shutdown = Stopping<'a>;

    fn flush(&mut self, _: Side, pipe: &mut crate::connection::rf::Pipe) -> Result<(), u32> {
        pipe.flush(self).map(|_| ())
    }

    fn stop(self) -> Result<Self::Shutdown, u32> {
        Radio::stop(self)
    }

    fn poll_stop(stopping: &mut Self::Shutdown) {
        stopping.poll();
    }

    fn exchange(&mut self, pair: &mut Pair) -> [Result<(), u32>; 2] {
        let radio = self;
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
        #[cfg(feature = "rf-controller")]
        {
            use usb_composite::rf::diagnostics::{Event, record};
            record(
                side,
                if online {
                    Event::Connected
                } else {
                    Event::Disconnected
                },
            );
        }
        if online {
            link.fetch_or(ONLINE, Ordering::Release);
        } else {
            link.store(LOST, Ordering::Release);
        }
    }
}
