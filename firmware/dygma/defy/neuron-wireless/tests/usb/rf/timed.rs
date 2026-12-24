use super::*;
use crate::{Event, MockDriver, Usb, address_and_configure, drain, shortcut_settings};
use dygma_device::defy::trial::{Stage, rf_typing};
use dygma_neuron_wireless::rf_session::{self, Gateway, Outcome};
use std::{
    cell::Cell,
    future::poll_fn,
    pin::pin,
    task::{Context, Poll, Waker},
};

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Continuous,
    Dock,
    Held,
    Silent,
    BusLoss,
    Fault,
    Offline(Side),
    Busy,
    LightingFault(Side),
    StopFailure,
    LostRelease,
    Stalled,
    Mixed,
    Reconnect,
}

struct Air<'a> {
    case: Case,
    ms: &'a Cell<u64>,
    stopped: &'a Cell<u64>,
    polls: &'a Cell<u32>,
}

impl<'a> Gateway for Air<'a> {
    type Shutdown = &'a Cell<u32>;

    fn exchange(&mut self, pair: &mut Pair) -> [Result<(), u32>; 2] {
        let ms = self.ms.get();
        for side in SIDES {
            let pipe = pair.pipe(side);
            if self.case == Case::Mixed && side == Left
                || self.case == Case::Reconnect && side == Right && (180..280).contains(&ms)
            {
                pipe.set_online(false);
                continue;
            }
            pipe.set_online(true);
            if self.case == Case::Offline(side) && (180..280).contains(&ms) {
                continue;
            }
            let bytes = match (ms, side) {
                (10001, Left) => frame(side, 40, &[63]),
                (10001, Right) => frame(side, 40, &[76]),
                (10010, Right) => frame(side, HAS_KEYS, UP),
                (285, _) if self.case == Case::Offline(side) => frame(side, 2, &[]),
                (5, _) => frame(side, 2, &[]),
                (285, Right) if self.case == Case::Reconnect => frame(side, 2, &[]),
                _ if self.case == Case::Silent => Vec::new(),
                (100, Left) => frame(side, HAS_KEYS, CTRL),
                (150, Right) | (9999, Right) => frame(side, HAS_KEYS, P),
                (200, Right) if self.case == Case::LostRelease => Vec::new(),
                (200, Right) | (210, Right) | (250, Left) => frame(side, HAS_KEYS, UP),
                _ => Vec::new(),
            };
            let (rx, _) = pipe
                .gateway([&bytes, &[]], 64, MAX_RF_SIZE, |_| ())
                .unwrap();
            assert_eq!(rx.consumed(), bytes.len());
        }
        if self.case == Case::Busy && ((110..124).contains(&ms) || (165..179).contains(&ms)) {
            return [Err(1); 2];
        }
        if let Case::Offline(side) = self.case
            && (180..280).contains(&ms)
        {
            return SIDES.map(|hand| if hand == side { Err(1) } else { Ok(()) });
        }
        if self.case == Case::Fault && ms == 165 {
            return [Ok(()), Err(9)];
        }
        [Ok(()); 2]
    }

    fn flush(
        &mut self,
        side: Side,
        pipe: &mut dygma_neuron_wireless::connection::rf::Pipe,
    ) -> Result<(), u32> {
        if self.case == Case::LightingFault(side) {
            return Err(23);
        }
        pipe.gateway([&[], &[]], 0, MAX_RF_SIZE, |_| ()).unwrap();
        Ok(())
    }

    fn stop(self) -> Result<Self::Shutdown, u32> {
        self.stopped.set(self.ms.get());
        if self.case == Case::StopFailure {
            Err(17)
        } else {
            Ok(self.polls)
        }
    }

    fn poll_stop(polls: &mut Self::Shutdown) {
        polls.set(polls.get() + 1);
    }
}

fn next_tick(ms: &Cell<u64>) -> impl Future<Output = ()> + '_ {
    let before = ms.get();
    poll_fn(move |_| {
        if ms.get() == before {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
}

fn replay(case: Case) -> (Outcome, Vec<(u64, u8, u8)>) {
    replay_with::<true>(case)
}

fn replay_with<const TIMED: bool>(case: Case) -> (Outcome, Vec<(u64, u8, u8)>) {
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([1, 2], &events, &io);
    let mut settings = shortcut_settings();
    let ms = Cell::new(0);
    let stopped = Cell::new(u64::MAX);
    let polls = Cell::new(0);
    let delay = || next_tick(&ms);
    let bridge = dygma_neuron_wireless::bridge::Bridge::new(&events);
    let pins = [false, matches!(case, Case::Mixed | Case::Dock)];
    let mut dock = dygma_neuron_wireless::bridge::dock::PoweredDock::default();
    let mut previous = None;
    let split = poll_fn(|_| {
        use dygma_split_link::wired::Port;
        let tick = ms.get() as u32;
        if previous.replace(tick) != Some(tick) {
            if case == Case::Dock {
                use dygma_neuron_wireless::bridge::dock::StartupRoute;
                match dock.sample(
                    tick,
                    pins,
                    events.maintenance.host_seen() || events.online(),
                ) {
                    StartupRoute::Wait => return Poll::Pending,
                    StartupRoute::Dock => {
                        events.maintenance.stop_for_dock();
                        return Poll::Pending;
                    }
                    StartupRoute::Wired => panic!("unexpected wired probe"),
                }
            }
            bridge.tick(tick, pins);
            if case == Case::Mixed {
                if tick == 98 {
                    crate::typing::connect(&bridge, Port::Two, tick);
                }
                if (100..=250).contains(&tick) && tick.is_multiple_of(10) {
                    let key = if tick == 250 { UP } else { CTRL };
                    crate::typing::send(&bridge, Port::Two, tick, HAS_KEYS, &[key]);
                }
            }
        }
        if !TIMED && tick == 10100 {
            return Poll::Ready(());
        }
        Poll::<()>::Pending
    });
    let keyboard = pin!(embassy_futures::select::select(split, async {
        if TIMED {
            device.run_keyboard_only(driver, &mut settings).await;
        } else {
            device.run_with(driver, &mut settings).await;
        }
    }));
    let air = || Air {
        case,
        ms: &ms,
        stopped: &stopped,
        polls: &polls,
    };
    let now = || ms.get() * 1000;
    let inputs = || (case != Case::BusLoss || ms.get() < 160, pins);
    let session = async {
        if TIMED {
            rf_session::serve::<true, _, _>(&events, air(), now, inputs, delay, keyboard).await
        } else {
            rf_session::start_when_ready(
                &events,
                || events.maintenance.host_seen(),
                || {
                    assert!(case != Case::Dock);
                    Ok(air())
                },
                now,
                inputs,
                delay,
                keyboard,
            )
            .await
        }
    };
    let mut session = pin!(session);
    io.set_vbus(true);
    drain(session.as_mut());
    io.event(Event::Reset);
    if case != Case::Dock {
        address_and_configure(&io, &mut || drain(session.as_mut()));
    }
    let mut reports = Vec::new();
    for tick in 1..=10150 {
        ms.set(tick);
        if case == Case::Stalled && matches!(tick, 10000 | 10024) {
            io.limit_in(0x81, usize::from(tick == 10024));
        }
        let result = session
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        if !TIMED && tick == 9950 {
            post(&io, QUERY, &Request::WatchBattery { on: true });
            drain(session.as_mut());
            assert_eq!(incoming(&io).replies, [QUERY]);
        }
        if !TIMED && tick == 10050 {
            let updates = crate::commands::config_events(&io);
            assert!(
                matches!(updates.last(), Some(config_protocol::Event::Battery([l,r]))
                if l.level == Some(63) && r.level == Some(76)),
                "{updates:?}"
            );
            let mut query = |line| crate::request(&io, &mut || drain(session.as_mut()), line);
            assert_eq!(query("wireless.battery.left.level\n"), b"63 ");
            assert_eq!(query("wireless.battery.right.level\n"), b"76 ");
            query("lighting.wireless.key_brightness 82\n");
            assert_eq!(query("lighting.wireless.key_brightness\n"), b"82 ");
        }
        while let Some(report) = io.recv(0x81) {
            assert_eq!(report.len(), 30);
            reports.push((tick, report[1], report[4]));
        }
        if let Poll::Ready(result) = result {
            if case == Case::Dock {
                assert_eq!(tick, 1500);
                assert_eq!(stopped.get(), u64::MAX);
                assert_eq!(polls.get(), 0);
                assert!(events.maintenance.recovery_requested().is_none());
                return (result, reports);
            }
            let count = if case == Case::StopFailure { 0 } else { 50 };
            assert_eq!(polls.get(), count);
            assert_eq!(tick, stopped.get() + 50);
            return (result, reports);
        }
    }
    panic!("trial outlasted shutdown window")
}

#[test]
fn powered_dock_reaches_handoff_without_starting_rf() {
    assert_eq!(replay_with::<false>(Case::Dock), (Ok(0), vec![]));
}

#[test]
fn continuous_rf_keeps_configuration_and_both_batteries_live_until_maintenance() {
    let (result, reports) = replay_with::<false>(Case::Continuous);
    assert_eq!(result, Ok(0));
    assert_eq!(&reports[4..], &[(9999, 0, 8), (10010, 0, 0)]);
}

#[test]
fn continuous_rf_drains_on_power_loss_and_preserves_faults() {
    for (case, error) in [
        (Case::BusLoss, (Stage::STOP, 1, 0)),
        (Case::Fault, (Stage::RECEIVE, 9, 1)),
        (Case::LightingFault(Left), (Stage::RECEIVE, 23, 0)),
        (Case::StopFailure, (Stage::STOP, 17, 0)),
    ] {
        assert_eq!(replay_with::<false>(case).0, Err(error));
    }
}

#[test]
fn complete_session_releases_held_key_before_usb_return() {
    for case in [Case::Held, Case::LostRelease] {
        let (result, reports) = replay(case);
        assert_eq!(
            reports,
            [
                (100, 1, 0),
                (150, 1, 8),
                (if case == Case::Held { 200 } else { 210 }, 1, 0),
                (250, 0, 0),
                (9999, 0, 8),
                (10000, 0, 0)
            ]
        );
        assert_eq!(
            result,
            Ok(rf_typing::encode([
                2,
                if case == Case::Held { 4 } else { 3 }
            ]))
        );
    }
}

#[test]
fn trial_reports_faults_and_stops_the_radio() {
    for (case, error) in [
        (Case::Silent, (Stage::CONNECT, 1, rf_typing::encode([0; 2]))),
        (Case::BusLoss, (Stage::STOP, 1, 0)),
        (Case::Fault, (Stage::RECEIVE, 9, 1)),
        (Case::LightingFault(Left), (Stage::RECEIVE, 23, 0)),
        (Case::LightingFault(Right), (Stage::RECEIVE, 23, 1)),
        (Case::StopFailure, (Stage::STOP, 17, 0)),
    ] {
        assert_eq!(replay(case).0, Err(error));
    }
}

#[test]
fn usb_backpressure_does_not_drop_the_final_release() {
    let (outcome, reports) = replay(Case::Stalled);
    assert!(outcome.is_ok());
    assert_eq!(&reports[4..], &[(9999, 0, 8), (10024, 0, 0)]);
}

#[test]
fn wired_restart_returns_status_and_types_after_rf() {
    use crate::typing::{connect, send};
    use config_protocol::{Maintenance, Response};
    use dygma_device::defy::trial::{Mail, Mode, Report};
    use dygma_neuron_wireless::{Neuron, Platform, bridge::Bridge};
    use dygma_split_link::wired::Port;

    struct Board;
    impl Platform for Board {
        fn identity(&self) -> usb_composite::Identity {
            Neuron::default().identity()
        }
        fn maintenance_available(&self) -> bool {
            true
        }
    }

    let detail = replay(Case::Held).0.unwrap();
    let report = Report {
        mode: Mode::Rf,
        stage: Stage::COMPLETE,
        result: 0,
        detail,
    };
    let words = Mail::Result(report).encode();
    let Some(Mail::Result(restored)) = Mail::decode(words) else {
        panic!("invalid restart report")
    };
    let events = Events::new();
    events.maintenance.radio_status.set(Some(restored));
    let driver = MockDriver::default();
    let io = driver.io();
    let mut device = usb_composite::Usb::with_platform([1, 2], &events, &io, Board);
    let mut settings = shortcut_settings();
    let mut usb = pin!(device.run_with(driver, &mut settings));
    let mut poll = || drain(usb.as_mut());
    crate::configure(&io, &mut poll);
    post(&io, QUERY, &Request::Maintenance(Maintenance::RadioStatus));
    poll();
    for frame in crate::commands::reply(QUERY, &Response::Table(&report.bytes())) {
        assert_eq!(io.recv(0x82).as_deref(), Some(frame.as_slice()));
    }
    let bridge = Bridge::new(&events);
    bridge.tick(0, [true; 2]);
    connect(&bridge, Port::Two, 0);
    connect(&bridge, Port::One, 0);
    send(&bridge, Port::Two, 1, HAS_KEYS, &[CTRL]);
    send(&bridge, Port::One, 2, HAS_KEYS, &[P, UP]);
    send(&bridge, Port::Two, 3, HAS_KEYS, &[UP]);
    reports(&io, &mut poll, &[(1, 0), (1, 8), (1, 0), (0, 0)]);
}

#[test]
fn wired_left_and_rf_right_type_one_shortcut() {
    let (result, reports) = replay(Case::Mixed);
    assert_eq!(
        reports,
        [
            (100, 1, 0),
            (150, 1, 8),
            (200, 1, 0),
            (250, 0, 0),
            (9999, 0, 8),
            (10000, 0, 0)
        ]
    );
    assert_eq!(result, Ok(rf_typing::encode([0, 4])));
}

#[test]
fn dropped_right_hand_releases_p_while_ctrl_stays_down() {
    let (result, reports) = replay(Case::Reconnect);
    assert_eq!(
        reports,
        [
            (100, 1, 0),
            (150, 1, 8),
            (181, 1, 0),
            (250, 0, 0),
            (9999, 0, 8),
            (10000, 0, 0)
        ]
    );
    assert_eq!(result, Ok(rf_typing::encode([2, 2])));
}

#[test]
fn continuous_rf_stops_before_handing_both_cabled_halves_to_the_updater() {
    use crate::typing::{connect, send};
    use config_protocol::{
        LoaderStep::{Arm, Confirm},
        Maintenance::UpdateDefy,
    };
    use dygma_neuron_wireless::{Neuron, Platform, bridge::Bridge};
    use dygma_split_link::wired::Port;

    struct Board;
    impl Platform for Board {
        fn identity(&self) -> usb_composite::Identity {
            Neuron::default().identity()
        }
        fn loader_available(&self) -> bool {
            true
        }
        fn maintenance_available(&self) -> bool {
            true
        }
        fn prepare(&mut self, config: &mut keyboard_settings::Configuration) {
            config.save_state = keyboard_settings::SaveState::Loaded;
        }
        fn now_ms(&self) -> u64 {
            100
        }
    }

    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = usb_composite::Usb::with_platform([1, 2], &events, &io, Board);
    let ms = Cell::new(0);
    let stopped = Cell::new(u64::MAX);
    let polls = Cell::new(0);
    let delay = || next_tick(&ms);
    let keyboard = pin!(device.run(driver));
    let mut session = pin!(rf_session::serve::<false, _, _>(
        &events,
        Air {
            case: Case::Continuous,
            ms: &ms,
            stopped: &stopped,
            polls: &polls
        },
        || ms.get() * 1000,
        || (true, [true; 2]),
        delay,
        keyboard,
    ));
    crate::configure(&io, &mut || drain(session.as_mut()));
    let bridge = Bridge::new(&events);
    bridge.tick(100, [true; 2]);
    connect(&bridge, Port::Two, 100);
    connect(&bridge, Port::One, 100);
    for step in [Arm, Confirm] {
        post(&io, QUERY, &Request::Maintenance(UpdateDefy(step)));
        drain(session.as_mut());
        if step == Arm {
            assert_eq!(incoming(&io).replies, [QUERY]);
            assert_eq!(events.maintenance.recovery_requested(), None);
            assert_eq!(stopped.get(), u64::MAX);
            send(&bridge, Port::Two, 101, HAS_KEYS, &[&[1, 0, 0, 0, 0]]);
        }
    }
    for tick in 1..=50 {
        ms.set(tick);
        let result = session
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        if tick < 50 {
            assert!(result.is_pending());
        } else {
            assert_eq!(result, Poll::Ready(Ok(0)));
        }
    }
    assert_eq!(polls.get(), 50);
    assert_eq!(
        events.maintenance.recovery_requested(),
        Some(dygma_protocol::Recovery::Update)
    );
}

#[test]
fn offline_gateway_retains_the_other_hand_and_recovers() {
    for side in SIDES {
        let (result, reports) = replay_with::<false>(Case::Offline(side));
        assert_eq!(result, Ok(0));
        let (release, up) = if side == Left {
            ((200, 1, 0), 212)
        } else {
            ((212, 1, 0), 250)
        };
        assert_eq!(
            reports,
            [
                (100, 1, 0),
                (150, 1, 8),
                release,
                (up, 0, 0),
                (9999, 0, 8),
                (10010, 0, 0)
            ]
        );
    }
}

#[test]
fn simultaneous_read_gaps_preserve_the_shortcut() {
    assert_eq!(
        replay_with::<false>(Case::Busy),
        replay_with::<false>(Case::Continuous)
    );
}

#[test]
fn usb_address_prevents_docking_even_before_configuration() {
    use dygma_neuron_wireless::bridge::dock::{PoweredDock, StartupRoute};
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([1, 2], &events, &io);
    let mut settings = shortcut_settings();
    let mut usb = pin!(device.run_with(driver, &mut settings));
    io.set_vbus(true);
    drain(usb.as_mut());
    io.event(Event::Reset);
    drain(usb.as_mut());
    let mut gate = PoweredDock::default();
    let pins = [false, true];
    assert_eq!(
        gate.sample(0, pins, events.maintenance.host_seen()),
        StartupRoute::Wait
    );
    io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
    drain(usb.as_mut());
    assert!(!events.online());
    assert_eq!(
        gate.sample(1500, pins, events.maintenance.host_seen()),
        StartupRoute::Wired
    );
}
