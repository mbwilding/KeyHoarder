use super::{Bridge, Half, Port, staggered_keys, typing, verify_reconnected};
use crate::{Events, Io, MockDriver, Usb, drain, initial_reports, mount};
use dygma_neuron_wireless::vbus::PowerEvents;
use embassy_futures::join::join;
use embassy_usb::driver::Event;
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

fn startup(test: impl FnOnce(&Io, &mut dyn FnMut(usize))) -> usize {
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([0; 2], &events, &io);
    let bridge = Bridge::new(&events);
    let halves = [Half::default(), Half::default()];
    bridge.tick(0, [true; 2]);
    for port in [Port::One, Port::Two] {
        assert_eq!(typing::connect(&bridge, port, 0), [0, 0, 1, 0]);
    }
    let mut settings = crate::shortcut_settings();
    let mut runtime = pin!(join(
        bridge.run(&halves[0], &halves[1], || 1),
        device.run_with(driver, &mut settings)
    ));
    let peak = std::cell::Cell::new(0);
    let mut task = pin!(std::future::poll_fn(|cx| {
        let before = io.enables();
        let result = runtime.as_mut().poll(cx);
        peak.set(peak.get().max(io.enables() - before));
        result
    }));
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
        assert_eq!(io.recv(0x81), None);
    };
    test(&io, &mut input);
    assert!(io.pullup());
    assert_eq!(io.powered_writes(), 1);
    assert!(!events.online());
    io.event(Event::Reset);
    mount(&io, &mut poll);
    initial_reports(&io);
    assert!(io.pullup());
    verify_reconnected(&io, &events, &bridge, &halves, &mut poll);
    peak.get()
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
            assert_eq!(io.powered_writes(), 0);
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
fn reconnect_after_failed_regulator_wait_restarts_without_another_detach() {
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
        assert_eq!(io.powered_writes(), 0);
        assert!(!io.pullup());
        io.peripheral_ready();
        input(1);
    });
}

#[test]
fn missing_ready_keeps_both_sockets_live_until_a_late_flag_without_a_wake() {
    startup(|io, input| {
        io.power_irq(DETECTED, true, true);
        for turn in 0..128 {
            match turn {
                32 => io.power_irq(ALL, false, false),
                64 => io.power_irq(ALL, true, false),
                96 => io.power_irq(READY, true, true),
                _ => {}
            }
            input(turn % 2);
            assert!(io.power_available());
            assert_eq!(io.pullup_writes(), 0);
            assert!(!io.pullup());
        }
        io.peripheral_ready();
        input(0);
        assert_eq!(io.pullup_writes(), 1);
    });
}

#[test]
fn removal_during_pullup_forces_a_fresh_enable_even_after_rapid_return() {
    for (immediate, before_poll) in [(false, false), (true, false), (false, true)] {
        startup(|io, input| {
            io.power_irq(DETECTED, true, false);
            io.peripheral_ready();
            input(0);
            io.lose_power_before_pullup(immediate);
            if before_poll {
                io.reconnect_on_poll();
            }
            io.power_irq(READY, true, true);
            input(1);
            assert_eq!(io.pullup_writes(), 1);
            assert_eq!(io.powered_writes(), 0);
            assert!(!io.pullup());
            assert_eq!(io.power_available(), immediate || before_poll);
            io.power_irq(DETECTED, true, true);
            input(0);
            assert_eq!(io.pullup_writes(), 1);
            io.peripheral_ready();
            input(1);
            assert_eq!(io.pullup_writes(), 2);
        });
    }
}

#[test]
fn loss_on_live_recheck_prevents_a_stale_pullup_write() {
    startup(|io, input| {
        io.power_irq(DETECTED, true, false);
        io.peripheral_ready();
        input(0);
        io.lose_power_on_recheck();
        io.power_irq(READY, true, true);
        input(1);
        assert_eq!(io.pullup_writes(), 0);
        assert!(!io.power_available());
        io.power_irq(ALL, true, true);
        io.peripheral_ready();
        input(0);
        assert_eq!(io.pullup_writes(), 1);
    });
}

#[test]
fn delayed_removal_blocks_immediate_retries_on_stale_power() {
    let peak = startup(|io, input| {
        io.power_irq(DETECTED, true, true);
        input(0);
        io.defer_power(ALL, false, false);
        io.immediate_enables(64);
        io.peripheral_ready();
        input(1);
        assert_eq!(io.enables(), 1);
        assert_eq!(io.pullup_writes(), 0);
        io.defer_power(DETECTED, true, true);
        io.deliver_power();
        io.peripheral_ready();
        input(0);
    });
    assert_eq!(peak, 1);
}

#[test]
fn repeated_outages_hold_retries_until_pending_removal_is_delivered() {
    let peak = startup(|io, input| {
        io.defer_power(DETECTED, true, true);
        input(0);
        assert_eq!(io.enables(), 0);
        io.deliver_power();
        input(1);
        for round in 0..32 {
            let enabled = round + 1;
            io.defer_power(
                PowerEvents {
                    removed: true,
                    ..Default::default()
                },
                false,
                false,
            );
            io.peripheral_ready();
            input(round % 2);
            assert!(!io.power_available());
            assert_eq!(io.enables(), enabled);
            for late in [0, 1] {
                io.defer_power(DETECTED, true, false);
                io.defer_power(READY, true, true);
                input(late);
                assert_eq!(io.enables(), enabled);
                assert_eq!(io.pullup_writes(), 0);
                io.defer_power(ALL, false, false);
            }
            if round % 2 == 0 {
                io.deliver_power();
                input(0);
                assert!(!io.power_available());
            }
            io.defer_power(DETECTED, true, true);
            input(1);
            assert_eq!(io.enables(), enabled);
            io.deliver_power();
            input(0);
            assert_eq!(io.enables(), enabled + 1);
            assert!(io.power_available());
        }
        io.peripheral_ready();
        input(1);
        assert_eq!(io.pullup_writes(), 1);
    });
    assert_eq!(peak, 1);
}

#[test]
fn stale_regulator_readiness_waits_for_live_output_or_removal() {
    for unplug in [false, true] {
        let peak = startup(|io, input| {
            io.power_irq(DETECTED, true, true);
            input(0);
            io.defer_power(READY, true, false);
            io.immediate_enables(32);
            io.peripheral_ready();
            for turn in 0..32 {
                input(turn % 2);
                assert_eq!(io.enables(), 1);
                assert_eq!(io.pullup_writes(), 0);
            }
            if unplug {
                io.defer_power(ALL, false, false);
                input(0);
                assert!(!io.power_available());
                io.defer_power(DETECTED, true, true);
                input(1);
                assert_eq!(io.enables(), 1);
            }
            io.power_irq(READY, true, true);
            input(0);
            assert_eq!(io.enables(), if unplug { 2 } else { 1 });
        });
        assert_eq!(peak, 1);
    }
}
