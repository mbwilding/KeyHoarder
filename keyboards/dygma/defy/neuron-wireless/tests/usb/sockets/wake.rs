use super::{send_granted_keys, staggered_keys, staggered_session, typing};
use crate::{Event, Io, address_and_configure, released};

const UP: &[u8] = &[0; 5];
const P: &[u8] = &[0, 4, 0, 0, 0];
const CTRL: &[u8] = &[0, 0, 0, 0, 1];

fn remote_wake(io: &Io, poll: &mut dyn FnMut(), enable: bool) {
    io.setup([0, if enable { 3 } else { 1 }, 1, 0, 0, 0, 0, 0], &[]);
    poll();
    assert_eq!(io.control(), Some(Ok(vec![])));
}

#[test]
fn either_socket_wakes_once_on_a_fresh_press_and_resends_held_input() {
    for (late, right, left, held) in [(0, P, UP, (0, 8)), (1, UP, CTRL, (1, 0))] {
        staggered_session(|io, events, bridge, halves, poll| {
            remote_wake(io, poll, true);
            staggered_keys(halves, poll, &[right], &[left], late);
            typing::reports(io, poll, &[held]);
            io.event(Event::Suspend);
            poll();
            staggered_keys(halves, poll, &[right], &[left], 1 - late);
            staggered_keys(halves, poll, &[UP], &[UP], late);
            assert_eq!(io.wake_attempts(), 0);
            assert!(!events.online());
            assert_eq!(io.recv(0x83), None);

            staggered_keys(halves, poll, &[right], &[left], late);
            assert_eq!(io.wake_attempts(), 1);
            assert!(events.online());
            released(io);
            bridge.tick(1, [true; 2]);
            typing::reports(io, poll, &[held]);
            staggered_keys(halves, poll, &[UP], &[UP], 1 - late);
            typing::reports(io, poll, &[(0, 0)]);
            assert_eq!(io.wake_attempts(), 1);
        });
    }
}

#[test]
fn wake_requires_configuration_and_current_host_permission() {
    enum State {
        Default,
        Cleared,
        Unconfigured,
        Reset,
    }
    for state in [
        State::Default,
        State::Cleared,
        State::Unconfigured,
        State::Reset,
    ] {
        staggered_session(|io, events, _, halves, poll| {
            if !matches!(state, State::Default) {
                remote_wake(io, poll, true);
            }
            match state {
                State::Default => {}
                State::Cleared => remote_wake(io, poll, false),
                State::Unconfigured => {
                    io.setup([0, 9, 0, 0, 0, 0, 0, 0], &[]);
                    poll();
                    assert_eq!(io.control(), Some(Ok(vec![])));
                }
                State::Reset => {
                    io.event(Event::Reset);
                    address_and_configure(io, poll);
                }
            }
            io.event(Event::Suspend);
            poll();
            staggered_keys(halves, poll, &[P], &[CTRL], 0);
            assert_eq!(io.wake_attempts(), 0);
            assert!(!events.online());
            assert_eq!(io.recv(0x83), None);
        });
    }
}

#[test]
fn reset_and_power_loss_take_priority_over_a_simultaneous_wake_key() {
    enum Loss {
        Reset,
        Pulse,
        DuringPoll,
        Unplug,
    }
    for loss in [Loss::Reset, Loss::Pulse, Loss::DuringPoll, Loss::Unplug] {
        staggered_session(|io, events, _, halves, poll| {
            remote_wake(io, poll, true);
            io.event(Event::Suspend);
            for half in halves {
                half.request.set(Some(vec![2, 1]));
            }
            poll();
            assert!(!events.online());
            match loss {
                Loss::Reset => io.event(Event::Reset),
                Loss::Pulse => io.pulse(),
                Loss::DuringPoll => io.pulse_on_poll(),
                Loss::Unplug => io.set_vbus(false),
            }
            send_granted_keys(halves, poll, &[P], &[CTRL], 1);
            assert_eq!(io.wake_attempts(), 0);
            assert!(!events.online());
            assert_eq!(io.recv(0x83), None);
        });
    }
}

#[test]
fn unsupported_remote_wake_waits_for_host_resume_without_retrying_held_keys() {
    staggered_session(|io, events, bridge, halves, poll| {
        remote_wake(io, poll, true);
        io.reject_wake();
        io.event(Event::Suspend);
        poll();
        for late in [0, 1, 0, 1] {
            staggered_keys(halves, poll, &[P], &[UP], late);
            assert_eq!(io.wake_attempts(), 1);
            assert!(!events.online());
            assert_eq!(io.recv(0x83), None);
        }
        io.event(Event::Resume);
        poll();
        released(io);
        bridge.tick(1, [true; 2]);
        typing::reports(io, poll, &[(0, 8)]);
        assert_eq!(io.wake_attempts(), 1);
    });
}

#[test]
fn immediate_resuspend_before_the_next_scan_does_not_count_a_held_key_twice() {
    staggered_session(|io, events, _, halves, poll| {
        remote_wake(io, poll, true);
        io.event(Event::Suspend);
        poll();
        staggered_keys(halves, poll, &[P], &[UP], 0);
        assert_eq!(io.wake_attempts(), 1);
        released(io);
        io.event(Event::Suspend);
        poll();
        staggered_keys(halves, poll, &[P], &[UP], 1);
        assert_eq!(io.wake_attempts(), 1);
        assert!(!events.online());
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn pending_wake_survives_a_power_pulse_until_reset_and_requires_reconfiguration() {
    staggered_session(|io, events, bridge, halves, poll| {
        remote_wake(io, poll, true);
        io.hold_wake_until_reset();
        io.event(Event::Suspend);
        poll();
        staggered_keys(halves, poll, &[P], &[UP], 0);
        assert_eq!(io.wake_attempts(), 1);
        for late in [0, 1] {
            if late == 1 {
                io.pulse();
            }
            staggered_keys(halves, poll, &[UP, P, UP], &[CTRL], late);
            assert!(io.wake_waiting());
            assert!(!events.online());
            assert_eq!(io.recv(0x83), None);
        }
        io.event(Event::Reset);
        poll();
        assert!(!io.wake_waiting());
        assert_eq!(io.wake_attempts(), 1);
        assert!(!events.online());
        assert_eq!(io.recv(0x83), None);
        address_and_configure(io, poll);
        assert!(events.online());
        bridge.tick(1, [true; 2]);
        typing::reports(io, poll, &[(1, 0)]);
        staggered_keys(halves, poll, &[UP], &[UP], 0);
        typing::reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn lens_hold_wakes_then_reports_once_on_the_resumed_scan() {
    staggered_session(|io, events, bridge, halves, poll| {
        let keys = format!("keymap.custom 54114 {}\n", "0 ".repeat(799));
        crate::request(io, poll, &keys);
        crate::request(io, poll, "keymap.onlyCustom 1\n");
        remote_wake(io, poll, true);
        io.event(Event::Suspend);
        poll();
        let down = &[1, 0, 0, 0, 0];
        staggered_keys(halves, poll, &[UP], &[down], 0);
        assert_eq!(io.wake_attempts(), 1);
        assert!(events.online());
        crate::release_reports(io);
        bridge.tick(1, [true; 2]);
        poll();
        let mut report = [0; 64];
        report[..4].copy_from_slice(&[5, 0xaa, 4, 2]);
        assert_eq!(io.recv(0x83).unwrap(), report);
        staggered_keys(halves, poll, &[UP], &[down], 1);
        assert_eq!(io.recv(0x83), None);
        staggered_keys(halves, poll, &[UP], &[UP], 0);
        report[3] = 0;
        assert_eq!(io.recv(0x83).unwrap(), report);
        assert_eq!(io.recv(0x83), None);
    });
}
