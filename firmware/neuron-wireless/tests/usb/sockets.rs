use defy_core::wired::Port;
use embassy_futures::join::join;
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
}

impl Socket for &Half {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        assert!(self.armed.replace(tx.to_vec()).is_empty());
        poll_fn(|_| {
            let Some(data) = self.request.take() else {
                return Poll::Pending;
            };
            self.armed.take();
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
        let mut sockets = pin!(join(
            bridge.serve(Port::One, &one, || ms.get()),
            bridge.serve(Port::Two, &two, || ms.get()),
        ));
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
            let mut socket = pin!(bridge.serve(Port::One, &half, || ms.get()));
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
