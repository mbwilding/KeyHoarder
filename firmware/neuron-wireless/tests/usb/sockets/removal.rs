use super::{Half, staggered_keys, staggered_session, typing};
use crate::{Event, Io, address_and_configure};
use neuron_wireless::vbus::PowerEvents;

const P: &[u8] = &[0, 4, 0, 0, 0];
const CTRL: &[u8] = &[0, 0, 0, 0, 1];
const UP: &[u8] = &[0; 5];

fn writes(io: &Io, capacity: usize) {
    io.limit_in(0x82, capacity);
    io.limit_in(0x83, capacity);
}

fn block_writes(io: &Io, halves: &[Half; 2], poll: &mut dyn FnMut(), late: usize) {
    writes(io, 0);
    io.send(1, b"hardware.version\n");
    staggered_keys(halves, poll, &[P], &[CTRL], late);
    assert_eq!(io.recv(0x82), None);
    assert_eq!(io.recv(0x83), None);
}

fn defer_outage(io: &Io) {
    io.defer_power(
        PowerEvents {
            removed: true,
            ..Default::default()
        },
        false,
        false,
    );
    io.defer_power(
        PowerEvents {
            detected: true,
            ready: true,
            removed: false,
        },
        true,
        true,
    );
}

#[test]
fn delayed_removal_across_reset_and_configuration_preserves_fresh_writes() {
    for late in [0, 1] {
        for after_config in [false, true] {
            staggered_session(|io, events, bridge, halves, poll| {
                block_writes(io, halves, poll, late);
                defer_outage(io);
                io.event(Event::Reset);
                poll();
                assert!(!events.online());
                if !after_config {
                    io.deliver_power();
                    poll();
                }
                address_and_configure(io, poll);
                assert!(events.online());
                assert_eq!(io.recv(0x82), None);
                writes(io, 0);
                io.setup([0x21, 9, 1, 2, 2, 0, 2, 0], &[1, 3]);
                io.send(1, b"version\n");
                bridge.tick(1, [true; 2]);
                staggered_keys(halves, poll, &[UP], &[CTRL], 1 - late);
                assert_eq!(io.control(), Some(Ok(vec![])));
                assert_eq!(events.leds(), 3);
                if after_config {
                    io.deliver_power();
                }
                writes(io, 16);
                poll();
                assert!(events.online());
                assert_eq!(events.leds(), 3);
                assert_eq!(
                    io.recv(0x82).unwrap(),
                    concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype\r\n.\r\n").as_bytes()
                );
                assert_eq!(io.recv(0x82), None);
                typing::reports(io, poll, &[(1, 0), (1, 8), (1, 0)]);
                staggered_keys(halves, poll, &[UP], &[UP], late);
                typing::reports(io, poll, &[(0, 0)]);
            });
        }
    }
}

#[test]
fn pending_removal_prevents_stale_writes_before_interrupt_delivery() {
    staggered_session(|io, events, _, halves, poll| {
        block_writes(io, halves, poll, 0);
        defer_outage(io);
        writes(io, 16);
        staggered_keys(halves, poll, &[UP], &[UP], 1);
        assert!(!events.online());
        assert_eq!(io.recv(0x82), None);
        assert_eq!(io.recv(0x83), None);
        io.deliver_power();
        poll();
        assert!(!events.online());
    });
}

#[test]
fn new_outage_on_configuration_ack_prevents_initial_reports() {
    for late in [0, 1] {
        staggered_session(|io, events, _, halves, poll| {
            block_writes(io, halves, poll, late);
            defer_outage(io);
            io.event(Event::Reset);
            io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
            poll();
            assert_eq!(io.control(), Some(Ok(vec![])));
            io.on_next_accept(defer_outage);
            io.setup([0, 9, 1, 0, 0, 0, 0, 0], &[]);
            poll();
            assert_eq!(io.control(), Some(Ok(vec![])));
            assert!(!events.online());
            staggered_keys(halves, poll, &[UP], &[UP], 1 - late);
            assert_eq!(io.recv(0x82), None);
            assert_eq!(io.recv(0x83), None);
            io.deliver_power();
            io.event(Event::Reset);
            address_and_configure(io, poll);
            assert!(events.online());
        });
    }
}

#[test]
fn first_interrupt_after_configuration_still_cancels_writes_for_new_outage() {
    for late in [0, 1] {
        staggered_session(|io, events, bridge, halves, poll| {
            block_writes(io, halves, poll, late);
            defer_outage(io);
            io.event(Event::Reset);
            address_and_configure(io, poll);
            assert!(events.online());
            bridge.tick(1, [true; 2]);
            block_writes(io, halves, poll, 1 - late);
            defer_outage(io);
            io.deliver_power();
            writes(io, 16);
            poll();
            assert!(!events.online());
            assert_eq!(io.recv(0x82), None);
            assert_eq!(io.recv(0x83), None);
            io.event(Event::Reset);
            address_and_configure(io, poll);
            assert!(events.online());
            assert_eq!(io.recv(0x82), None);
        });
    }
}
