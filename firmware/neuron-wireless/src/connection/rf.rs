//! Host replay of two RF links, from gateway queues to keyboard callbacks.
use super::{
    hands::Hands,
    link::{Backend, CONNECTED, DISCONNECTED, Link, Signals, State},
};
use defy_core::Matrix;
use defy_protocol::{
    Error, HAS_KEYS, Packet, SLOT_SIZE, Side,
    rf::{self, Incoming, QUEUE_CAPACITY, Receive, Transmit, Transmitter},
};
use heapless::Deque;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Release {
    #[default]
    Stock,
    OnDetach,
    LatchedLoss,
}

pub struct Pipe {
    side: Side,
    online: bool,
    lost: bool,
    link: Link,
    rx: Deque<[u8; SLOT_SIZE], QUEUE_CAPACITY>,
    tx: Transmitter,
}

impl Pipe {
    fn new(side: Side) -> Self {
        let mut link = Link::default();
        link.enable(Backend::Rf);
        Self {
            side,
            online: false,
            lost: false,
            link,
            rx: Deque::new(),
            tx: Transmitter::default(),
        }
    }

    pub fn set_online(&mut self, online: bool) {
        self.lost |= self.online && !online;
        self.online = online;
        self.tx.set_connected(online);
        if !online {
            self.rx.clear();
        }
    }

    pub fn state(&self) -> State {
        self.link.state
    }

    pub fn gateway<T>(
        &mut self,
        rx: [&[u8]; 2],
        max_load: usize,
        free: usize,
        send: impl FnOnce(&[u8]) -> T,
    ) -> Option<(Receive, Transmit<T>)> {
        if !self.online {
            return None;
        }
        let received = rf::receive(rx[0], rx[1], max_load, |packet| {
            self.rx
                .push_back(packet.to_spi_slot().expect("decoded frame fits one slot"))
                .is_ok()
        });
        Some((received, self.tx.transmit(free, send)))
    }

    fn dispatch(
        &mut self,
        now_us: u64,
        hands: &mut Hands,
        release: Release,
    ) -> Result<Option<u8>, Error> {
        let lost = core::mem::take(&mut self.lost) && release == Release::LatchedLoss;
        let packet = self.rx.front().map(Packet::from_spi_slot).transpose()?;
        let effects = self.link.step(
            now_us,
            Signals {
                rf: self.online && !lost,
                spi: false,
                can_send: self.tx.queued() < QUEUE_CAPACITY,
                command: packet.map(|p| p.command),
                wrong_device: packet
                    .is_some_and(|p| rf::incoming(self.side, p) == Incoming::Reconnect),
            },
        );
        if let Some(command) = effects.send {
            let request = Packet {
                device: 0,
                command,
                more: false,
                payload: &[],
            };
            self.tx.enqueue(rf::outgoing(self.side, request)?)?;
        }
        let result = match effects.callback {
            Some(CONNECTED) => {
                hands.connected(rf::side_device(self.side), false);
                Ok(())
            }
            Some(DISCONNECTED) => {
                hands.disconnected(rf::side_device(self.side));
                Ok(())
            }
            Some(HAS_KEYS) => hands
                .keys(packet.expect("key callback requires a received frame"))
                .map(|_| ()),
            _ => Ok(()),
        };
        if effects.read {
            self.rx.pop_front();
        }
        if effects.detach {
            if release != Release::Stock && effects.callback != Some(DISCONNECTED) {
                hands.detach_rf(self.side);
            }
            self.rx.clear();
            self.tx.clear();
        }
        result.map(|_| effects.callback)
    }
}

pub struct Pair {
    pipes: [Pipe; 2],
    hands: Hands,
    release: Release,
}

impl Default for Pair {
    fn default() -> Self {
        Self::new(Release::Stock)
    }
}

impl Pair {
    pub fn new(release: Release) -> Self {
        Self {
            pipes: [Pipe::new(Side::Left), Pipe::new(Side::Right)],
            hands: Hands::default(),
            release,
        }
    }
    pub fn pipe(&mut self, side: Side) -> &mut Pipe {
        &mut self.pipes[usize::from(side == Side::Right)]
    }

    pub fn dispatch(&mut self, now_us: u64) -> [Result<Option<u8>, Error>; 2] {
        self.pipes
            .each_mut()
            .map(|pipe| pipe.dispatch(now_us, &mut self.hands, self.release))
    }

    pub fn matrix(&self) -> Matrix {
        self.hands.matrix()
    }
}
