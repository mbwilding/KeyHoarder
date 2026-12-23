use super::{Half, POLL, typing};
use crate::{Event, Events, Io, MockDriver, Ready, Usb, drain};
use dygma_neuron_wireless::bridge::Bridge;
use dygma_split_link::wired::Port;
use embassy_futures::join::join;
use std::{
    pin::pin,
    sync::{Arc, atomic::Ordering},
    task::{Context, Waker},
};

const CONFIGURE: [u8; 8] = [0, 9, 1, 0, 0, 0, 0, 0];
const DESCRIPTOR: [u8; 8] = [0x81, 6, 0, 0x22, 0, 0, 255, 0];
const REPORT: &[u8] = dygma_device::defy::usb::REPORT_DESCRIPTOR.split_at(200).0;

pub(super) fn with_turns(test: impl FnOnce(&Io, &Events, &mut dyn FnMut() -> bool)) {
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
    crate::configure(&io, &mut || drain(task.as_mut()));
    bridge.tick(0, [true; 2]);
    for port in [Port::One, Port::Two] {
        typing::connect(&bridge, port, 0);
    }
    let ready = Arc::new(Ready::default());
    let waker = Waker::from(ready.clone());
    let mut turn = || {
        for half in &halves {
            let data = half.request.take().unwrap_or_else(|| POLL.to_vec());
            half.request.set(Some(data));
        }
        assert!(
            task.as_mut()
                .poll(&mut Context::from_waker(&waker))
                .is_pending()
        );
        for half in &halves {
            assert!(half.request.take().is_none());
            assert!(!half.armed.borrow().is_empty());
        }
        ready.0.swap(false, Ordering::Relaxed)
    };
    test(&io, &events, &mut turn);
}

#[test]
fn both_sockets_rearm_between_complete_requests_in_ready_bursts() {
    for (request, expected) in [(CONFIGURE, &[][..]), (DESCRIPTOR, REPORT)] {
        with_turns(|io, events, turn| {
            io.limit_in(0x81, 0);
            for _ in 0..32 {
                io.setup(request, &[]);
            }
            for index in 0..32 {
                let again = turn();
                assert_eq!(io.control().unwrap().unwrap(), expected);
                assert_eq!(io.control(), None);
                assert!(events.online());
                if index < 31 {
                    assert!(again);
                }
            }
            for _ in 0..16 {
                if !turn() {
                    break;
                }
            }
            assert!(!turn());
            let resynchronised = crate::commands::incoming(io).events;
            assert!(
                resynchronised
                    .iter()
                    .all(|e| *e == crate::ConfigEvent::Layer(0))
            );
            assert_eq!(io.control(), None);
        });
    }
}

#[test]
fn bus_reset_between_requests_clears_blocked_reports_and_allows_reconfiguration() {
    with_turns(|io, events, turn| {
        io.limit_in(0x81, 0);
        io.setup(CONFIGURE, &[]);
        assert!(turn());
        assert!(events.online());
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(io.control(), None);
        assert_eq!(io.recv(0x81), None);

        io.event(Event::Reset);
        io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
        io.setup(CONFIGURE, &[]);
        io.setup(DESCRIPTOR, &[]);
        assert!(turn());
        assert!(!events.online());
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(io.control(), None);
        assert_eq!(io.recv(0x81), None);
        assert!(turn());
        assert!(events.online());
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(io.control(), None);
        turn();
        assert_eq!(io.control().unwrap().unwrap(), REPORT);
        assert_eq!(io.control(), None);
        for _ in 0..3 {
            turn();
        }
        crate::released(io);
    });
}
