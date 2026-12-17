use super::{Bridge, Half, Port, staggered_keys, typing, verify_reconnected};
use crate::{Events, Io, MockDriver, Usb, address_and_configure, drain};
use embassy_futures::join::join;
use embassy_usb::driver::Event;
use neuron_wireless::vbus::PowerEvents;
use std::pin::pin;

const DETECTED: PowerEvents = PowerEvents {
    removed: false,
    detected: true,
    ready: false,
};
const READY: PowerEvents = PowerEvents {
    removed: false,
    detected: false,
    ready: true,
};
const ALL: PowerEvents = PowerEvents {
    removed: true,
    detected: true,
    ready: true,
};

fn startup(test: impl FnOnce(&Io, &mut dyn FnMut(usize))) {
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([0; 2], &events, io.removed());
    let bridge = Bridge::new(&events);
    let halves = [Half::default(), Half::default()];
    bridge.tick(0, [true; 2]);
    for port in [Port::One, Port::Two] {
        assert_eq!(typing::connect(&bridge, port, 0), [0, 0, 1, 0]);
    }
    let mut task = pin!(join(
        bridge.run(&halves[0], &halves[1], || 1),
        device.run(driver)
    ));
    let mut poll = || drain(task.as_mut());
    poll();
    let mut input = |late| {
        staggered_keys(
            &halves,
            &mut poll,
            &[&[0, 4, 0, 0, 0], &[0; 5]],
            &[&[0, 0, 0, 0, 1]],
            late,
        );
        assert!(!events.online());
        assert_eq!(io.recv(0x83), None);
    };
    test(&io, &mut input);
    assert!(io.pullup());
    assert_eq!(io.connections(), 1);
    assert!(!events.online());
    io.event(Event::Reset);
    address_and_configure(&io, &mut poll);
    assert!(io.pullup());
    verify_reconnected(&io, &events, &bridge, &halves, &mut poll);
}

#[test]
fn delayed_regulator_requires_live_output_even_with_all_flags_set() {
    startup(|io, input| {
        io.power_irq(DETECTED, true, false);
        input(0);
        assert!(io.power_available());
        io.peripheral_ready();
        for late in [1, 0] {
            io.power_irq(ALL, true, false);
            input(late);
            assert!(!io.pullup());
        }
        io.power_irq(READY, true, true);
        input(1);
    });
}

#[test]
fn regulator_ready_before_peripheral_does_not_connect_early() {
    startup(|io, input| {
        io.power_irq(ALL, true, true);
        input(1);
        assert!(!io.pullup());
        io.peripheral_ready();
        input(0);
    });
}

#[test]
fn combined_removal_and_ready_abort_enable_at_either_wait() {
    for peripheral_first in [false, true] {
        startup(|io, input| {
            io.power_irq(DETECTED, true, false);
            if peripheral_first {
                io.peripheral_ready();
            }
            input(0);
            assert!(io.power_available());
            io.power_irq(ALL, false, true);
            input(1);
            assert_eq!(io.power_available(), !peripheral_first);
            if !peripheral_first {
                io.peripheral_ready();
                input(0);
            }
            assert!(!io.power_available());
            assert_eq!(io.connections(), 0);
            io.power_irq(ALL, true, true);
            input(1);
            assert!(!io.pullup());
            io.peripheral_ready();
            input(0);
        });
    }
}

#[test]
fn reconnect_during_peripheral_wait_discards_old_regulator_readiness() {
    startup(|io, input| {
        io.power_irq(DETECTED, true, true);
        input(0);
        io.power_irq(ALL, false, false);
        input(1);
        io.power_irq(ALL, true, false);
        io.peripheral_ready();
        input(0);
        assert!(!io.pullup());
        io.power_irq(READY, true, true);
        input(1);
    });
}

#[test]
fn reconnect_after_failed_regulator_wait_can_leave_pullup_off_until_next_detach() {
    startup(|io, input| {
        io.power_irq(DETECTED, true, false);
        io.peripheral_ready();
        input(0);
        io.power_irq(ALL, false, false);
        io.reconnect_on_poll();
        input(1);
        assert!(io.vbus() && io.power_available());
        io.power_irq(READY, true, true);
        input(0);
        assert_eq!(io.connections(), 0);
        assert!(!io.pullup());

        io.power_irq(ALL, false, false);
        input(1);
        assert!(!io.power_available());
        io.power_irq(DETECTED, true, true);
        io.peripheral_ready();
        input(0);
    });
}
