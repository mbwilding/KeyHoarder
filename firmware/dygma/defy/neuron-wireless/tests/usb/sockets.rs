mod bursts;
mod channel;
mod lifecycle;
pub(super) mod lighting_wired;
mod removal;
mod startup;
mod tables;
mod trial;
mod wake;

use super::commands::{PARTIAL, QUERY, incoming, partial, query, rest};
use super::typing;
use dygma_neuron_wireless::bridge::{Bridge, Socket};
use dygma_protocol::{HAS_KEYS, Side};
use dygma_split_link::wired::Port;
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
    delay: Cell<u8>,
    follow_up_delay: Cell<u8>,
}

impl Socket for &Half {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        assert!(self.armed.replace(tx.to_vec()).is_empty());
        poll_fn(|cx| {
            if let Some(remaining) = self.delay.get().checked_sub(1) {
                self.delay.set(remaining);
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            let Some(data) = self.request.take() else {
                return Poll::Pending;
            };
            self.armed.take();
            self.request.set(self.follow_up.take());
            self.delay.set(self.follow_up_delay.take());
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
        assert_eq!(io.recv(0x81).unwrap()[0], 2);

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
    port: Port,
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
        self.send_slots(command, &[payload]);
    }

    fn send_slots(&mut self, command: u8, payloads: &[&[u8]]) {
        let data = typing::frame(self.port, command, payloads);
        assert!(matches!(self.clock(&POLL)[1], 0x80 | 0x82 | 0x85));
        assert!(!matches!(self.clock(&[2, 1])[1], 0 | 0xff));
        assert_eq!(self.clock(&POLL), [2, 0x80]);
        assert_eq!(&self.clock(&data)[..2], [2, 0x80]);
        assert_eq!(self.clock(&POLL), [2, 0x80]);
    }

    fn request(&mut self) {
        assert_eq!(self.clock(&POLL), [2, 0x85]);
        assert!(!matches!(self.clock(&[2, 2])[1], 0 | 0xff));
    }

    fn read(&mut self, command: u8, more: bool) -> Vec<u8> {
        self.request();
        let data = self.clock(&[0xff; 34]);
        assert_eq!(&data[..2], [34, 3]);
        let packet = dygma_protocol::Packet::from_spi_slot(data[2..].try_into().unwrap()).unwrap();
        assert_eq!(
            (packet.device, packet.command, packet.more),
            (5, command, more)
        );
        packet.payload.to_vec()
    }

    fn handshake(&mut self) -> Vec<u8> {
        self.send(1, &[]);
        self.read(1, false);
        self.send(2, &[]);
        self.read(2, true);
        self.read(51, true);
        let status = self.read(52, true);
        assert_eq!(self.read(42, true), [1]);
        status
    }
}

#[test]
fn presence_poll_discards_stale_headers_before_reconnecting_with_held_keys() {
    held_key_reconnect(false);
}

#[cfg(feature = "half-recovery")]
#[test]
fn half_restart_releases_held_keys_without_waiting_for_link_timeout() {
    held_key_reconnect(true);
}

fn held_key_reconnect(restart: bool) {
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
                port: Port::One,
                half: &half,
                poll: &mut poll,
            };
            assert_eq!(master.clock(&POLL), [2, 0x82]);
            master.handshake();
            for (command, count) in [(23, 3), (24, 10), (25, 10), (20, 1)] {
                for _ in 0..count {
                    master.read(command, true);
                }
            }
            master.read(21, false);
            let held = [0, 4, 0, 0, 0];
            master.send(dygma_protocol::HAS_KEYS, &held);
            usb();
            let pressed = io.recv(0x81).unwrap();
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
            #[cfg(feature = "half-recovery")]
            if restart {
                bridge.disconnect_halves();
            }
            ms.set(if restart { 1 } else { 1000 });
            bridge.tick(ms.get(), [false; 2]);
            usb();
            let mut release = [0; 30];
            release[0] = 1;
            assert_eq!(io.recv(0x81).unwrap(), release);
            assert_eq!(bridge.connected(Port::One), None);
            ms.set(ms.get() + 400);
            bridge.tick(ms.get(), [true; 2]);
            assert_eq!(master.clock(&POLL), stale);
            master.handshake();
            master.send(dygma_protocol::HAS_KEYS, &held);
            usb();
            assert_eq!(io.recv(0x81).unwrap(), pressed);
            assert_eq!(io.recv(0x81), None);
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
        typing::connect(&bridge, Port::One, 0);
        typing::connect(&bridge, Port::Two, 0);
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
        for (half, port, down) in [
            (&halves[0], Port::One, [0, 4, 0, 0, 0]),
            (&halves[1], Port::Two, [0, 0, 0, 0, 1]),
        ] {
            let taps: [&[u8]; 4] = [&down, &[0; 5], &down, &[0; 5]];
            half.request.set(Some(typing::frame(port, HAS_KEYS, &taps)));
            half.follow_up.set(Some(POLL.to_vec()));
        }
        poll();
        for half in &halves {
            assert!(half.request.take().is_none());
            assert!(half.follow_up.take().is_none());
            assert!(matches!(half.armed.borrow()[1], 0x82 | 0x85));
        }
        typing::reports(io, usb, &[(0, 8), (1, 8), (1, 0), (0, 0)].repeat(2));
    });
}

#[test]
fn staggered_batches_keep_configuration_live_and_release_keys_after_hid_backpressure() {
    use super::{Events, MockDriver, Usb};
    use embassy_futures::join::join;

    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([0; 2], &events, &io);
    let bridge = Bridge::new(&events);
    let halves = [Half::default(), Half::default()];
    let ms = Cell::new(0);
    let mut settings = crate::shortcut_settings();
    let mut task = pin!(join(
        bridge.run(&halves[0], &halves[1], || ms.get()),
        device.run_with(driver, &mut settings)
    ));
    let mut poll = || super::drain(task.as_mut());
    super::configure(&io, &mut poll);
    bridge.tick(0, [true; 2]);
    typing::connect(&bridge, Port::One, 0);
    typing::connect(&bridge, Port::Two, 0);

    io.limit_in(0x81, 0);
    let mut step = |send: &dyn Fn(), reply: u16| {
        ms.set(ms.get() + 1);
        send();
        poll();
        assert_eq!(incoming(&io).replies, [reply]);
        assert_eq!(io.recv(0x81), None);
        for half in &halves {
            assert!(half.request.take().is_none());
            assert_eq!(*half.armed.borrow(), [2, 0x80]);
        }
    };

    for round in 0..=6 {
        for half in &halves {
            half.request.set(Some(vec![2, 1]));
        }
        step(
            &|| {
                query(&io);
                partial(&io);
            },
            QUERY,
        );
        for (i, port, down) in [
            (0, Port::One, [0, 4, 0, 0, 0]),
            (1, Port::Two, [0, 0, 0, 0, 1]),
        ] {
            let taps: [&[u8]; 4] = [&down, &[0; 5], &down, &[0; 5]];
            let count = if round == 6 { 1 } else { 4 };
            halves[i]
                .request
                .set(Some(typing::frame(port, HAS_KEYS, &taps[..count])));
        }
        halves[1 - round % 2].delay.set(1 + (round % 3) as u8);
        step(&|| rest(&io), PARTIAL);
    }
    io.limit_in(0x81, 1);
    let mut keys = Vec::new();
    for _ in 0..51 {
        poll();
        let Some(packet) = io.recv(0x81) else { break };
        assert_eq!(io.recv(0x81), None);
        if packet[0] == 1 {
            keys.push((packet[1], packet[4]));
        }
    }
    assert_eq!(keys.len(), 50);
    let mut previous = (0, 0);
    for &(modifier, bits) in &keys {
        assert_ne!(modifier != previous.0, bits != previous.1);
        previous = (modifier, bits);
    }
    assert_eq!(keys.last(), Some(&(1, 8)));

    halves[0].request.set(Some(POLL.to_vec()));
    ms.set(ms.get() + 500);
    poll();
    bridge.tick(ms.get() + 500, [true, false]);
    assert_eq!(bridge.connected(Port::Two), None);
    assert_eq!(bridge.connected(Port::One), Some(Side::Right));
    typing::reports(&io, &mut poll, &[(0, 8)]);
    bridge.tick(ms.get() + 1000, [false; 2]);
    typing::reports(&io, &mut poll, &[(0, 0)]);
}

#[test]
fn late_status_after_eighth_slot_is_serviced_before_usb_gets_a_turn() {
    super::session(|io, events, usb| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true; 2]);
        for port in [Port::One, Port::Two] {
            typing::connect(&bridge, port, 0);
        }
        for port in [Port::One, Port::Two] {
            bridge.transfer(port, 1, &[2, 1]).unwrap();
        }
        let halves = [Half::default(), Half::default()];
        let mut sockets = pin!(bridge.run(&halves[0], &halves[1], || 2));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        for (i, port) in [Port::One, Port::Two].into_iter().enumerate() {
            halves[i]
                .request
                .set(Some(typing::frame(port, HAS_KEYS, &[&[0; 5][..]; 4])));
            halves[i].follow_up.set(Some(POLL.to_vec()));
            halves[i].follow_up_delay.set(8);
        }
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        for half in &halves {
            assert!(half.request.take().is_none());
            assert!(matches!(half.armed.borrow()[1], 0x82 | 0x85));
        }
        typing::reports(io, usb, &[]);
    });
}

fn staggered_session(
    test: impl FnOnce(&super::Io, &super::Events, &Bridge, &[Half; 2], &mut dyn FnMut()),
) {
    use super::{Events, MockDriver, Usb};
    use embassy_futures::join::join;

    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([0; 2], &events, &io);
    let bridge = Bridge::new(&events);
    let halves = [Half::default(), Half::default()];
    let mut settings = crate::shortcut_settings();
    let mut task = pin!(join(
        bridge.run(&halves[0], &halves[1], || 1),
        device.run_with(driver, &mut settings)
    ));
    let mut poll = || super::drain(task.as_mut());
    super::configure(&io, &mut poll);
    bridge.tick(0, [true; 2]);
    for port in [Port::One, Port::Two] {
        typing::connect(&bridge, port, 0);
    }
    test(&io, &events, &bridge, &halves, &mut poll);
}

fn staggered_keys(
    halves: &[Half; 2],
    poll: &mut dyn FnMut(),
    right: &[&[u8]],
    left: &[&[u8]],
    late: usize,
) {
    for half in halves {
        half.request.set(Some(vec![2, 1]));
    }
    poll();
    send_granted_keys(halves, poll, right, left, late);
}

fn send_granted_keys(
    halves: &[Half; 2],
    poll: &mut dyn FnMut(),
    right: &[&[u8]],
    left: &[&[u8]],
    late: usize,
) {
    for (i, port, keys) in [(0, Port::One, right), (1, Port::Two, left)] {
        assert!(halves[i].request.take().is_none());
        assert_eq!(*halves[i].armed.borrow(), [2, 0x80]);
        halves[i]
            .request
            .set(Some(typing::frame(port, HAS_KEYS, keys)));
    }
    halves[late].delay.set(2);
    poll();
    for half in halves {
        assert!(half.request.take().is_none());
        assert_eq!(*half.armed.borrow(), [2, 0x80]);
    }
}

#[test]
fn paused_control_read_allows_staggered_keys_and_configuration() {
    staggered_session(|io, events, _, halves, poll| {
        io.allow_control_packets(1);
        io.setup([0x81, 6, 0, 0x22, 0, 0, 255, 0], &[]);
        poll();
        query(io);
        staggered_keys(halves, poll, &[&[0, 4, 0, 0, 0]], &[&[0, 0, 0, 0, 1]], 0);
        typing::reports(io, poll, &[(1, 0), (1, 8)]);
        assert_eq!(incoming(io).replies, [QUERY]);
        assert_eq!(io.control(), None);
        assert_eq!(events.leds(), 0);
        io.allow_control_packets(2);
        poll();
        assert_eq!(io.control(), None);
        io.allow_control_packets(2);
        io.setup([0x21, 9, 1, 2, 0, 0, 2, 0], &[1, 7]);
        poll();
        assert_eq!(
            io.control().unwrap().unwrap(),
            &dygma_device::defy::usb::REPORT_DESCRIPTOR[..200]
        );
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(events.leds(), 7);
    });
}

#[test]
fn suspend_drops_blocked_hid_and_resumes_only_still_held_keys() {
    use super::Event;
    staggered_session(|io, events, bridge, halves, poll| {
        io.limit_in(0x81, 0);
        partial(io);
        let p = &[0, 4, 0, 0, 0];
        let ctrl = &[0, 0, 0, 0, 1];
        let up = &[0; 5];
        staggered_keys(halves, poll, &[p], &[ctrl], 1);
        io.event(Event::Suspend);
        poll();
        assert!(!events.online());
        io.limit_in(0x81, 16);
        staggered_keys(halves, poll, &[up, p, up], &[ctrl], 0);
        assert_eq!(io.recv(0x81), None);
        io.event(Event::Resume);
        poll();
        assert!(events.online());
        super::released(io);
        bridge.tick(2, [true; 2]);
        query(io);
        typing::reports(io, poll, &[(1, 0)]);
        assert_eq!(incoming(io).replies, [QUERY]);
        staggered_keys(halves, poll, &[up], &[up], 1);
        typing::reports(io, poll, &[(0, 0)]);
    });
}

#[derive(Clone, Copy)]
enum Interrupted {
    Descriptor(usize),
    Leds,
    UnknownReport,
    OversizedReport,
}

impl Interrupted {
    const CASES: [Self; 6] = [
        Self::Descriptor(1),
        Self::Descriptor(2),
        Self::Descriptor(3),
        Self::Leds,
        Self::UnknownReport,
        Self::OversizedReport,
    ];

    fn pause(self, io: &super::Io, poll: &mut dyn FnMut()) {
        match self {
            Self::Descriptor(count) => {
                io.allow_control_packets(count);
                io.setup([0x81, 6, 0, 0x22, 0, 0, 255, 0], &[]);
            }
            Self::Leds => {
                io.allow_control_packets(0);
                io.setup([0x21, 9, 1, 2, 0, 0, 2, 0], &[1, 7]);
            }
            Self::UnknownReport => {
                io.allow_control_packets(0);
                io.setup([0x21, 9, 5, 2, 0, 0, 64, 0], &[5; 64]);
            }
            Self::OversizedReport => {
                io.allow_control_packets(1);
                io.setup([0x21, 9, 5, 2, 0, 0, 65, 0], &[5; 65]);
            }
        }
        poll();
        assert!(io.control_paused());
        assert_eq!(io.control(), None);
    }
}

#[test]
fn new_setup_replaces_partial_control_without_resetting_transport() {
    for interrupted in Interrupted::CASES {
        staggered_session(|io, events, _, halves, poll| {
            partial(io);
            interrupted.pause(io, poll);
            staggered_keys(halves, poll, &[&[0, 4, 0, 0, 0]], &[&[0, 0, 0, 0, 1]], 0);
            typing::reports(io, poll, &[(1, 0), (1, 8)]);
            io.setup([0x80, 6, 0, 1, 0, 0, 18, 0], &[]);
            rest(io);
            staggered_keys(halves, poll, &[&[0; 5]], &[&[0; 5]], 1);
            assert_eq!(
                io.control().unwrap().unwrap(),
                &dygma_device::defy::usb::DESCRIPTORS[..18]
            );
            assert_eq!(io.control(), None);
            assert!(events.online());
            assert_eq!(events.leds(), 0);
            assert_eq!(incoming(io).replies, [PARTIAL]);
            typing::reports(io, poll, &[(1, 0), (0, 0)]);
            io.setup([0x21, 9, 1, 2, 0, 0, 2, 0], &[1, 3]);
            poll();
            assert_eq!(io.control(), Some(Ok(vec![])));
            assert_eq!(events.leds(), 3);
        });
    }
}

#[test]
fn usb_reset_aborts_control_and_reconfigures_with_both_sockets_live() {
    for interrupted in Interrupted::CASES {
        staggered_session(|io, events, bridge, halves, poll| {
            io.setup([0x21, 9, 1, 2, 0, 0, 2, 0], &[1, 3]);
            poll();
            assert_eq!(io.control(), Some(Ok(vec![])));
            assert_eq!(events.leds(), 3);
            io.limit_in(0x81, 0);
            partial(io);
            interrupted.pause(io, poll);
            let p = &[0, 4, 0, 0, 0];
            let ctrl = &[0, 0, 0, 0, 1];
            let up = &[0; 5];
            staggered_keys(halves, poll, &[p], &[ctrl], 1);
            io.event(super::Event::Reset);
            staggered_keys(halves, poll, &[up], &[ctrl], 0);
            assert!(!events.online());
            assert_eq!(events.leds(), 0);
            assert_eq!(io.control(), None);
            assert_eq!(io.recv(0x81), None);
            assert_eq!(bridge.connected(Port::One), Some(Side::Right));
            assert_eq!(bridge.connected(Port::Two), Some(Side::Left));
            super::address_and_configure(io, poll);
            assert!(events.online());
            assert_eq!(io.control(), None);
            bridge.tick(2, [true; 2]);
            query(io);
            typing::reports(io, poll, &[(1, 0)]);
            assert_eq!(incoming(io).replies, [QUERY]);
            staggered_keys(halves, poll, &[up], &[up], 1);
            typing::reports(io, poll, &[(0, 0)]);
        });
    }
}

#[test]
fn immediate_reconfiguration_invalidates_blocked_writes_on_both_interfaces() {
    staggered_session(|io, events, bridge, halves, poll| {
        io.limit_in(0x81, 0);
        io.limit_in(0x82, 0);
        query(io);
        Interrupted::Descriptor(3).pause(io, poll);
        let up = &[0; 5];
        staggered_keys(halves, poll, &[&[0, 4, 0, 0, 0]], &[&[0, 0, 0, 0, 1]], 0);
        assert_eq!(io.recv(0x82), None);
        assert_eq!(io.recv(0x81), None);

        io.event(super::Event::Reset);
        for half in halves {
            half.request.set(Some(vec![2, 1]));
        }
        super::address_and_configure(io, poll);
        assert!(events.online());
        assert_eq!(io.control(), None);
        assert!(incoming(io).replies.is_empty());
        bridge.tick(1, [true; 2]);
        typing::reports(io, poll, &[(1, 0), (1, 8)]);
        query(io);
        send_granted_keys(halves, poll, &[up], &[up], 1);
        typing::reports(io, poll, &[(1, 0), (0, 0)]);
        assert_eq!(incoming(io).replies, [QUERY]);
    });
}

fn verify_reconnected(
    io: &super::Io,
    events: &super::Events,
    bridge: &Bridge,
    halves: &[Half; 2],
    poll: &mut dyn FnMut(),
) {
    assert!(events.online());
    assert_eq!(events.leds(), 0);
    assert_eq!(bridge.connected(Port::One), Some(Side::Right));
    assert_eq!(bridge.connected(Port::Two), Some(Side::Left));
    io.setup([0x81, 6, 0, 0x22, 0, 0, 255, 0], &[]);
    io.setup([0x21, 9, 1, 2, 0, 0, 2, 0], &[1, 3]);
    query(io);
    bridge.tick(1, [true; 2]);
    typing::reports(io, poll, &[(1, 0)]);
    assert_eq!(
        io.control().unwrap().unwrap(),
        &dygma_device::defy::usb::REPORT_DESCRIPTOR[..200]
    );
    assert_eq!(io.control(), Some(Ok(vec![])));
    assert_eq!(io.control(), None);
    assert_eq!(events.leds(), 3);
    assert_eq!(incoming(io).replies, [QUERY]);
    staggered_keys(halves, poll, &[&[0; 5]], &[&[0; 5]], 1);
    typing::reports(io, poll, &[(0, 0)]);
}

#[test]
fn power_loss_between_requests_disables_usb_until_reenumeration() {
    staggered_session(|io, events, bridge, halves, poll| {
        partial(io);
        poll();
        io.set_vbus(false);
        poll();
        assert!(!io.power_available());
        assert!(!events.online());
        staggered_keys(
            halves,
            poll,
            &[&[0, 4, 0, 0, 0], &[0; 5]],
            &[&[0, 0, 0, 0, 1]],
            0,
        );
        io.set_vbus(true);
        poll();
        assert!(io.power_available());
        assert!(!events.online());
        io.event(super::Event::Reset);
        super::address_and_configure(io, poll);
        verify_reconnected(io, events, bridge, halves, poll);
    });
}

#[test]
fn without_sampling_pending_packet_masks_vbus_loss_until_host_reset() {
    for interrupted in Interrupted::CASES {
        staggered_session(|io, events, bridge, halves, poll| {
            io.limit_in(0x81, 0);
            partial(io);
            interrupted.pause(io, poll);
            io.set_vbus(false);
            poll();
            let p = &[0, 4, 0, 0, 0];
            let up = &[0; 5];
            let ctrl = &[0, 0, 0, 0, 1];
            for late in [0, 1] {
                staggered_keys(halves, poll, &[p, up], &[ctrl], late);
                bridge.tick(1, [true; 2]);
                poll();
                assert!(io.power_available());
                assert!(events.online());
                assert!(io.control_paused());
                assert_eq!(io.control(), None);
                assert_eq!(io.recv(0x81), None);
            }
            io.set_vbus(true);
            poll();
            assert!(io.control_paused());
            assert!(events.online());
            io.event(super::Event::Reset);
            poll();
            assert!(!events.online());
            assert!(!io.control_paused());
            assert_eq!(io.control(), None);
            super::address_and_configure(io, poll);
            verify_reconnected(io, events, bridge, halves, poll);
        });
    }
}

#[test]
fn setup_without_reset_after_missed_power_loss_preserves_old_session() {
    staggered_session(|io, events, bridge, halves, poll| {
        io.limit_in(0x81, 0);
        partial(io);
        Interrupted::Descriptor(1).pause(io, poll);
        io.set_vbus(false);
        staggered_keys(
            halves,
            poll,
            &[&[0, 4, 0, 0, 0], &[0; 5]],
            &[&[0, 0, 0, 0, 1]],
            0,
        );
        assert!(io.control_paused());
        io.set_vbus(true);
        io.setup([0x80, 6, 0, 1, 0, 0, 18, 0], &[]);
        poll();
        assert_eq!(
            io.control().unwrap().unwrap(),
            &dygma_device::defy::usb::DESCRIPTORS[..18]
        );
        assert_eq!(io.control(), None);
        assert!(!io.control_paused());
        assert!(events.online());
        rest(io);
        io.limit_in(0x81, 16);
        typing::reports(io, poll, &[(1, 0), (1, 8), (1, 0)]);
        assert_eq!(incoming(io).replies, [PARTIAL]);

        io.event(super::Event::Reset);
        super::address_and_configure(io, poll);
        verify_reconnected(io, events, bridge, halves, poll);
    });
}

#[test]
fn sampled_power_loss_invalidates_transport_while_control_is_pending() {
    for interrupted in Interrupted::CASES {
        for reset in [false, true] {
            staggered_session(|io, events, bridge, halves, poll| {
                io.setup([0x21, 9, 1, 2, 0, 0, 2, 0], &[1, 7]);
                io.limit_in(0x81, 0);
                partial(io);
                let p = &[0, 4, 0, 0, 0];
                let ctrl = &[0, 0, 0, 0, 1];
                let up = &[0; 5];
                staggered_keys(halves, poll, &[p], &[ctrl], 1);
                assert_eq!(io.control(), Some(Ok(vec![])));
                assert_eq!(events.leds(), 7);
                interrupted.pause(io, poll);
                io.set_vbus(false);
                for late in [0, 1] {
                    events.sample_vbus(io.vbus());
                    bridge.tick(1, [true; 2]);
                    staggered_keys(halves, poll, &[up, p, up], &[ctrl], late);
                    assert!(io.control_paused());
                    assert!(io.power_available());
                    assert!(!events.online());
                    assert_eq!(events.leds(), 0);
                }
                io.set_vbus(true);
                events.sample_vbus(io.vbus());
                io.limit_in(0x81, 16);
                poll();
                assert_eq!(io.recv(0x81), None);
                assert!(!events.online());
                assert!(io.control_paused());
                if reset {
                    io.event(super::Event::Reset);
                    poll();
                } else {
                    io.setup([0x80, 6, 0, 1, 0, 0, 18, 0], &[]);
                    poll();
                    assert_eq!(
                        io.control().unwrap().unwrap(),
                        &dygma_device::defy::usb::DESCRIPTORS[..18]
                    );
                }
                assert_eq!(io.control(), None);
                assert!(!io.control_paused());
                assert!(!events.online());
                super::address_and_configure(io, poll);
                verify_reconnected(io, events, bridge, halves, poll);
            });
        }
    }
}

#[test]
fn latched_removal_drops_stale_keys_before_replacement_setup() {
    for interrupted in Interrupted::CASES {
        staggered_session(|io, events, bridge, halves, poll| {
            io.limit_in(0x81, 0);
            partial(io);
            interrupted.pause(io, poll);
            let up = &[0; 5];
            let p = &[0, 4, 0, 0, 0];
            let ctrl = &[0, 0, 0, 0, 1];
            staggered_keys(halves, poll, &[p, up], &[ctrl], 0);
            events.sample_vbus(io.vbus());
            io.pulse();
            io.pulse();
            io.limit_in(0x81, 16);
            io.setup([0x21, 9, 1, 2, 0, 0, 2, 0], &[1, 7]);
            staggered_keys(halves, poll, &[up], &[ctrl], 1);
            assert_eq!(io.control(), Some(Err(())));
            assert_eq!(io.control(), None);
            assert_eq!(events.leds(), 0);
            assert!(!events.online());
            assert_eq!(io.recv(0x81), None);
            events.sample_vbus(io.vbus());
            assert!(!events.online());
            super::address_and_configure(io, poll);
            verify_reconnected(io, events, bridge, halves, poll);
        });
    }
}

#[test]
fn removal_during_bus_poll_precedes_blocked_hid_and_configuration_writes() {
    staggered_session(|io, events, bridge, halves, poll| {
        io.limit_in(0x81, 0);
        io.limit_in(0x82, 0);
        query(io);
        staggered_keys(
            halves,
            poll,
            &[&[0, 4, 0, 0, 0], &[0; 5]],
            &[&[0, 0, 0, 0, 1]],
            0,
        );
        io.limit_in(0x81, 16);
        io.limit_in(0x82, 16);
        io.pulse_on_poll();
        poll();
        assert!(!events.online());
        assert_eq!(io.recv(0x81), None);
        assert_eq!(io.recv(0x82), None);
        io.event(super::Event::Reset);
        super::address_and_configure(io, poll);
        verify_reconnected(io, events, bridge, halves, poll);
    });
}

#[test]
fn immediate_configuration_supersedes_only_earlier_removals() {
    staggered_session(|io, events, bridge, halves, poll| {
        let ctrl = &[0, 0, 0, 0, 1];
        let up = &[0; 5];
        for late in [0, 1] {
            io.limit_in(0x81, 0);
            staggered_keys(halves, poll, &[up], &[ctrl], late);
            io.pulse_on_poll();
            io.event(super::Event::Reset);
            super::address_and_configure(io, poll);
            events.sample_vbus(io.vbus());
            poll();
            verify_reconnected(io, events, bridge, halves, poll);
            io.pulse();
            poll();
            assert!(!events.online());
            super::address_and_configure(io, poll);
        }
    });
}

#[test]
fn brief_outage_invalidates_session_even_when_ep0_stays_pending() {
    for interrupted in Interrupted::CASES {
        staggered_session(|io, events, bridge, halves, poll| {
            partial(io);
            interrupted.pause(io, poll);
            events.sample_vbus(io.vbus());
            io.pulse();
            let ctrl = &[0, 0, 0, 0, 1];
            let up = &[0; 5];
            for late in [0, 1] {
                staggered_keys(halves, poll, &[&[0, 4, 0, 0, 0], up], &[ctrl], late);
                assert!(io.control_paused());
                assert!(io.power_available());
                assert!(!events.online());
                assert_eq!(io.recv(0x81), None);
            }
            events.sample_vbus(io.vbus());
            assert!(!events.online());
            io.event(super::Event::Reset);
            super::address_and_configure(io, poll);
            verify_reconnected(io, events, bridge, halves, poll);
        });
    }
}
