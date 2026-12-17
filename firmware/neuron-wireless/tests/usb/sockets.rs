use defy_core::wired::Port;
use neuron_wireless::wired::{Bridge, Socket};
use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    pin::pin,
    task::{Context, Poll, Waker},
};

#[derive(Default)]
struct Half {
    armed: RefCell<Vec<u8>>,
    request: Cell<Option<Vec<u8>>>,
    follow_up: Cell<Option<Vec<u8>>>,
}

impl Socket for &Half {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        assert!(self.armed.replace(tx.to_vec()).is_empty());
        poll_fn(|_| {
            let Some(data) = self.request.take() else {
                return Poll::Pending;
            };
            self.armed.take();
            self.request.set(self.follow_up.take());
            Poll::Ready(rx.get_mut(..data.len()).map(|buf| {
                buf.copy_from_slice(&data);
                data.len()
            }))
        })
        .await
    }
}

#[test]
fn concurrent_sockets_rearm_independently_after_short_and_overflowed_requests() {
    super::session(|io, events, usb| {
        let bridge = Bridge::new(events);
        let one = Half::default();
        let two = Half::default();
        let ms = Cell::new(u32::MAX - 500);
        let mut sockets = pin!(bridge.run(&one, &two, || ms.get()));
        let mut poll = || {
            assert!(
                sockets
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        };
        let check = |a, b| {
            assert_eq!(*one.armed.borrow(), [2, a]);
            assert_eq!(*two.armed.borrow(), [2, b]);
        };
        poll();
        check(0x82, 0x82);
        one.request.set(Some(vec![2, 1]));
        poll();
        check(0x80, 0x82);
        ms.set(499);
        bridge.tick(ms.get(), [true; 2]);
        poll();
        check(0x80, 0x82);
        assert!(events.mouse(0, 1, 0, 0, 0));
        usb();
        assert_eq!(io.recv(0x83).unwrap()[0], 2);

        one.request.set(Some(vec![0, 0]));
        two.request.set(Some(vec![2, 1]));
        poll();
        check(0x82, 0x80);
        one.request.set(Some(vec![0; 131]));
        two.request.set(Some(vec![2]));
        poll();
        poll();
        check(0x81, 0x81);
        one.request.set(Some(vec![2, 1]));
        poll();
        check(0x80, 0x81);
    });
}

const POLL: [u8; 2] = [0xff; 2];

struct Master<'a> {
    half: &'a Half,
    poll: &'a mut dyn FnMut(),
}

impl Master<'_> {
    fn clock(&mut self, mosi: &[u8]) -> Vec<u8> {
        let mut miso = self.half.armed.borrow().clone();
        assert!(!miso.is_empty());
        miso.resize(mosi.len(), 0xff);
        self.half.request.set(Some(mosi.to_vec()));
        (self.poll)();
        miso
    }

    fn send(&mut self, command: u8, payload: &[u8]) {
        let slot = defy_protocol::Packet {
            command,
            device: 2,
            more: false,
            payload,
        }
        .to_spi_slot()
        .unwrap();
        assert!(matches!(self.clock(&POLL)[1], 0x80 | 0x82 | 0x85));
        assert!(!matches!(self.clock(&[2, 1])[1], 0 | 0xff));
        assert_eq!(self.clock(&POLL), [2, 0x80]);
        let mut data = vec![34, 3];
        data.extend(slot);
        assert_eq!(&self.clock(&data)[..2], [2, 0x80]);
        assert_eq!(self.clock(&POLL), [2, 0x80]);
    }

    fn request(&mut self) {
        assert_eq!(self.clock(&POLL), [2, 0x85]);
        assert!(!matches!(self.clock(&[2, 2])[1], 0 | 0xff));
    }

    fn read(&mut self, command: u8, more: bool) {
        self.request();
        let data = self.clock(&[0xff; 34]);
        assert_eq!(&data[..2], [34, 3]);
        let packet = defy_protocol::Packet::from_spi_slot(data[2..].try_into().unwrap()).unwrap();
        assert_eq!(
            (packet.device, packet.command, packet.more),
            (5, command, more)
        );
    }

    fn handshake(&mut self) {
        self.send(1, &[]);
        self.read(1, false);
        self.send(2, &[]);
        self.read(2, true);
        self.read(51, true);
        self.read(52, false);
    }
}

#[test]
fn presence_poll_discards_stale_headers_before_reconnecting_with_held_keys() {
    for stale in [[2, 0x80], [34, 3], [2, 0x81], [2, 0x85], [2, 0x82]] {
        super::session(|io, events, usb| {
            let bridge = Bridge::new(events);
            let half = Half::default();
            let ms = Cell::new(0);
            bridge.tick(0, [true; 2]);
            let idle = Half::default();
            let mut socket = pin!(bridge.run(&half, &idle, || ms.get()));
            let mut poll = || {
                assert!(
                    socket
                        .as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_pending()
                )
            };
            poll();
            let mut master = Master {
                half: &half,
                poll: &mut poll,
            };
            assert_eq!(master.clock(&POLL), [2, 0x82]);
            master.handshake();
            let held = [0, 4, 0, 0, 0];
            master.send(defy_protocol::HAS_KEYS, &held);
            usb();
            let pressed = io.recv(0x83).unwrap();
            assert_eq!(pressed[4], 8);
            match stale[1] {
                0x80 => {
                    master.clock(&[2, 1]);
                }
                3 => {
                    master.send(53, &[0]);
                    master.request();
                }
                0x81 => {
                    master.clock(&[1, 1]);
                }
                0x85 => master.send(53, &[0]),
                _ => {}
            }
            ms.set(1000);
            bridge.tick(1000, [false; 2]);
            usb();
            let mut release = [0; 30];
            release[0] = 1;
            assert_eq!(io.recv(0x83).unwrap(), release);
            assert_eq!(bridge.connected(Port::One), None);
            ms.set(1400);
            bridge.tick(1400, [true; 2]);
            assert_eq!(master.clock(&POLL), stale);
            master.handshake();
            master.send(defy_protocol::HAS_KEYS, &held);
            usb();
            assert_eq!(io.recv(0x83).unwrap(), pressed);
            assert_eq!(io.recv(0x83), None);
        });
    }
}

struct Acquiring<'a> {
    acquired: &'a Cell<bool>,
    half: &'a Half,
}

impl Socket for Acquiring<'_> {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        poll_fn(|_| {
            if self.acquired.get() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
        self.half.exchange(tx, rx).await
    }
}

#[test]
fn first_pending_can_precede_either_ready_buffer() {
    for first in [0, 1] {
        super::session(|_, events, _| {
            let bridge = Bridge::new(events);
            let halves = [Half::default(), Half::default()];
            let acquired = [Cell::new(false), Cell::new(false)];
            let bus = |i: usize| Acquiring {
                half: &halves[i],
                acquired: &acquired[i],
            };
            let mut sockets = pin!(bridge.run(bus(0), bus(1), || 0));
            let mut poll = || {
                assert!(
                    sockets
                        .as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_pending()
                );
                halves
                    .each_ref()
                    .map(|half| *half.armed.borrow() == [2, 0x82])
            };
            assert_eq!(poll(), [false; 2]);
            acquired[first].set(true);
            assert_eq!(poll(), [first == 0, first == 1]);
            assert_eq!(poll(), [first == 0, first == 1]);
            acquired[1 - first].set(true);
            assert_eq!(poll(), [true; 2]);
        });
    }
}

#[test]
fn coincident_batches_preserve_both_hands_and_service_the_next_poll_between_slots() {
    super::session(|io, events, usb| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true; 2]);
        super::typing::connect(&bridge, Port::One, 0);
        super::typing::connect(&bridge, Port::Two, 0);
        let halves = [Half::default(), Half::default()];
        let mut sockets = pin!(bridge.run(&halves[0], &halves[1], || 1));
        let mut poll = || {
            assert!(
                sockets
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            )
        };
        poll();
        for half in &halves {
            half.request.set(Some(vec![2, 1]));
        }
        poll();
        for (half, device, down) in [
            (&halves[0], 2, [0, 4, 0, 0, 0]),
            (&halves[1], 1, [0, 0, 0, 0, 1]),
        ] {
            let mut batch = vec![130, 3];
            for (i, payload) in [down, [0; 5], down, [0; 5]].iter().enumerate() {
                batch.extend(
                    defy_protocol::Packet {
                        command: 10,
                        device,
                        more: i != 3,
                        payload,
                    }
                    .to_spi_slot()
                    .unwrap(),
                );
            }
            half.request.set(Some(batch));
            half.follow_up.set(Some(POLL.to_vec()));
        }
        poll();
        for half in &halves {
            assert!(half.request.take().is_none());
            assert!(half.follow_up.take().is_none());
            assert!(matches!(half.armed.borrow()[1], 0x82 | 0x85));
        }
        super::typing::reports(io, usb, &[(0, 8), (1, 8), (1, 0), (0, 0)].repeat(2));
    });
}
