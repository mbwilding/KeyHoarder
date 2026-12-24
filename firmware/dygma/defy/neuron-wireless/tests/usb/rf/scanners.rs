#[path = "../../support/cable.rs"]
mod cable;
#[path = "../../../../tests/radio_startup.rs"]
mod radio_startup;

use super::*;
use cable::Cable;
use defy_half::{
    Half,
    coprocessor::{Frame, spi::Link},
    radio::{Pipe, Radio},
};
use dygma_neuron_wireless::{
    bridge::Bridge,
    connection::{Selector, Signals},
};
use dygma_split_link::wired::Port;

struct Scanner<'a> {
    side: Side,
    radio: Radio<'a>,
    spi: Link,
    downstream: Option<Vec<u8>>,
}

impl<'a> Scanner<'a> {
    fn new(half: &'a mut Half, side: Side) -> Self {
        Self {
            side,
            radio: radio_startup::open(half, side),
            spi: Link::default(),
            downstream: None,
        }
    }

    fn reconfigure(self, address: rf::Address, now: u32) -> Self {
        let Self {
            side,
            radio,
            mut spi,
            downstream,
        } = self;
        assert!(downstream.is_none());
        let mut setup = radio.reconfigure(now).unwrap();
        assert_eq!(
            setup.accept(
                now,
                Frame {
                    command: 0x8004,
                    payload: &[1; 6]
                }
            ),
            Err(Error::UnexpectedDevice)
        );
        for (command, payload) in [
            (0x8001, &[1][..]),
            (0x8004, &[42; 6]),
            (0x8002, &[0, 0]),
            (Frame::read_pipe(side).command | 0x8000, &[1, 2, 3]),
            (0x4013, if side == Left { &[1][..] } else { &[2][..] }),
        ] {
            radio_startup::input(&mut spi, Frame { command, payload }, |frame| {
                setup.accept(now, frame).unwrap()
            });
        }
        let radio = radio_startup::configure(setup, &mut spi, side, address, Some(now));
        Self {
            side,
            radio,
            spi,
            downstream,
        }
    }

    fn input(&mut self, command: u16, payload: &[u8]) {
        radio_startup::input(&mut self.spi, Frame { command, payload }, |frame| {
            self.radio.receive(frame).unwrap()
        });
    }

    fn event(&mut self, command: u16) {
        self.input(command, &[if self.side == Left { 1 } else { 2 }]);
    }

    fn link(&mut self, pair: &mut Pair, online: bool) {
        if !online {
            self.downstream = None;
        }
        pair.pipe(self.side).set_online(online);
        self.event(if online { 0x4012 } else { 0x4013 });
    }

    fn start_read(&mut self) {
        self.event(0x4011);
        self.query(Frame::read_pipe(self.side).command);
        self.spi.complete(&[2, 0x82], |_| panic!()).unwrap();
    }

    fn query(&mut self, command: u16) {
        assert!(
            self.radio
                .transmit(|request| {
                    assert_eq!(
                        request,
                        Frame {
                            command,
                            payload: &[]
                        }
                    );
                    radio_startup::write(&mut self.spi, request);
                    true
                })
                .unwrap()
        );
    }

    fn read_latched(&mut self, pair: &mut Pair) {
        let read = Frame::read_pipe(self.side).command;
        self.query(read);
        let (_, tx) = pair
            .pipe(self.side)
            .gateway([&[], &[]], MAX_RF_SIZE + 1, MAX_RF_SIZE, |bytes| {
                self.input(read | 0x8000, bytes);
            })
            .unwrap();
        if tx == Transmit::Idle {
            self.input(read | 0x8000, &[]);
        }
    }

    fn drain_old_probe(&mut self) {
        self.query(1);
        let mut wire = [0; MAX_RF_SIZE];
        let probe = Packet {
            device: rf::NEURON,
            command: 1,
            more: false,
            payload: &[],
        }
        .write_rf(&mut wire)
        .unwrap();
        self.input(if self.side == Left { 0x801f } else { 0x8211 }, probe);
        assert!(!self.radio.transmit(|_| panic!()).unwrap());
        self.input(0x8001, &[1]);
        assert!(!self.radio.transmit(|_| panic!()).unwrap());
    }

    fn offer(&mut self) -> Vec<u8> {
        let mut upstream = Vec::new();
        let read = Frame::read_pipe(self.side).command;
        let tx = if self.side == Left { 0x17 } else { 0x18 };
        let sent = self
            .radio
            .transmit(|frame| {
                let wire = radio_startup::write(&mut self.spi, frame);
                let (frame, _) = Frame::parse(&wire).unwrap();
                if frame.command == read {
                    assert!(frame.payload.is_empty());
                } else {
                    assert_eq!(frame.command, tx);
                    assert!(!frame.payload.is_empty());
                    upstream.extend_from_slice(frame.payload);
                }
                true
            })
            .unwrap();
        if sent {
            if upstream.is_empty() {
                let bytes = self.downstream.take().expect("read without queued data");
                self.input(read | 0x8000, &bytes);
            } else {
                self.input(0x8002, &[0, 0]);
            }
        }
        upstream
    }

    fn step(&mut self, pair: &mut Pair, now: u32, rows: &[u8]) {
        self.radio
            .advance(now, rows != UP, || rows.try_into().unwrap());
        let upstream = self.offer();
        let pipe = pair.pipe(self.side);
        if self.radio.pipe() == Pipe::Down {
            assert!(upstream.is_empty());
            return;
        }
        let free = if self.downstream.is_none() {
            MAX_RF_SIZE
        } else {
            0
        };
        let (rx, _) = pipe
            .gateway([&upstream, &[]], MAX_RF_SIZE + 1, free, |bytes| {
                assert!(self.downstream.replace(bytes.to_vec()).is_none());
                self.event(0x4011);
                assert!(self.offer().is_empty());
            })
            .unwrap();
        assert_eq!(rx.consumed(), upstream.len());
    }
}

#[test]
fn timed_out_read_releases_usb_even_without_a_gateway_disconnect() {
    for side in SIDES {
        session(|io, events, poll| {
            let mut pair = Pair::new(Release::LatchedLoss);
            assert_eq!(pair.notify_host(Default::default(), true), [Ok(false); 2]);
            let mut half = radio_startup::paired(side);
            let mut hand = Scanner::new(&mut half, side);
            hand.link(&mut pair, true);
            let (down, held) = if side == Left {
                (CTRL, (1, 0))
            } else {
                (P, (0, 8))
            };
            for t in 0..60 {
                hand.step(&mut pair, t, if t < 50 { UP } else { down });
                turn(&mut pair, events, u64::from(t) * 1000);
            }
            reports(io, poll, &[held]);
            hand.start_read();
            hand.radio.advance(258, false, || down.try_into().unwrap());
            assert!(!hand.radio.transmit(|_| panic!()).unwrap());
            hand.radio.advance(259, false, || down.try_into().unwrap());
            assert_eq!(hand.radio.pipe(), Pipe::TimedOut);
            assert!(!hand.radio.transmit(|_| false).unwrap());
            hand.step(&mut pair, 260, down);
            turn(&mut pair, events, 260_000);
            assert_eq!(pair.pipe(side).state(), State::Connected);
            reports(io, poll, &[(0, 0)]);
            assert!(!hand.radio.transmit(|_| panic!()).unwrap());
        });
    }
}

#[test]
fn a_short_outage_without_pipe_events_cannot_leave_a_key_held() {
    for (side, down, held) in [(Left, CTRL, (1, 0)), (Right, P, (0, 8))] {
        for lost in 0..=3 {
            for start in [60, 610, 1610] {
                check_short_outage(side, down, held, lost, start);
            }
        }
    }
}

fn check_short_outage(side: Side, down: &[u8], held: (u8, u8), lost: u32, start: u32) {
    session(|io, events, poll| {
        let mut pair = Pair::new(Release::LatchedLoss);
        assert_eq!(pair.notify_host(Default::default(), true), [Ok(false); 2]);
        let mut half = radio_startup::paired(side);
        let mut hand = Scanner::new(&mut half, side);
        hand.link(&mut pair, true);
        for t in 0..start {
            hand.step(&mut pair, t, if t < start - 10 { UP } else { down });
            turn(&mut pair, events, u64::from(t) * 1000);
        }
        reports(io, poll, &[held]);
        hand.start_read();
        hand.input(0x8002, &[8, 1]);
        hand.query(1);
        for t in start..=start + 5 {
            hand.radio.advance(t, false, || [0; 5]);
        }
        let mut resume = start + 6;
        for i in 0..lost {
            hand.spi.complete(&[2, 0x82], |_| panic!()).unwrap();
            resume = start + if i == 2 { 408 } else { 200 * (i + 1) };
            hand.radio.advance(resume - 1, false, || panic!());
            if i == 0 {
                hand.query(4);
            } else if i == 1 {
                hand.query(5);
            }
        }
        match lost {
            0 => hand.input(0x8001, &[1]),
            1 => hand.input(0x8004, &[42; 6]),
            2 => hand.input(0x8005, &[0; 8]),
            _ => assert!(!hand.radio.transmit(|_| false).unwrap()),
        }
        if lost < 3 {
            hand.read_latched(&mut pair);
        }
        for t in resume..resume + 14 {
            hand.step(&mut pair, t, UP);
            turn(&mut pair, events, u64::from(t) * 1000);
        }
        reports(io, poll, &[(0, 0)]);
        assert_eq!(pair.pipe(side).state(), State::Connected);
        if lost == 3 {
            assert_eq!(hand.radio.pipe(), Pipe::NeedsStartup);
            if start > 60 {
                let (packet, rest) = Packet::from_rf(hand.downstream.as_deref().unwrap()).unwrap();
                assert_eq!(packet.command, 40);
                assert!(packet.payload.is_empty() && rest.is_empty());
            }
            let ready = |payload| Frame {
                command: 0x4011,
                payload,
            };
            let wrong = if side == Left { [2] } else { [1] };
            assert_eq!(
                hand.radio.receive(ready(&wrong)),
                Err(Error::UnexpectedDevice)
            );
            assert_eq!(hand.radio.receive(ready(&[])), Err(Error::InvalidLength));
            hand.event(0x4011);
            assert_eq!(hand.radio.pipe(), Pipe::NeedsStartup);
            assert!(!hand.radio.transmit(|_| panic!()).unwrap());
        }
    });
}

#[test]
fn scanner_loss_during_ctrl_p_releases_only_that_hand_and_reconnects_cleanly() {
    #[derive(Clone, Copy)]
    enum Loss {
        Idle,
        Notified,
        Reading,
        LostStatus,
    }
    for lost in 0..2 {
        for (held, gap_ms, interrupted) in
            [Loss::Idle, Loss::Notified, Loss::Reading, Loss::LostStatus]
                .into_iter()
                .flat_map(|pending| {
                    [(true, 8), (false, 8), (true, 0), (false, 0)]
                        .map(|(held, gap)| (held, gap, pending))
                })
        {
            session(|io, events, poll| {
                let mut pair = Pair::new(Release::LatchedLoss);
                assert_eq!(pair.notify_host(Default::default(), true), [Ok(false); 2]);
                let mut left = radio_startup::paired(Left);
                let mut right = radio_startup::paired(Right);
                let mut hands = [
                    Scanner::new(&mut left, Left),
                    Scanner::new(&mut right, Right),
                ];
                for hand in &mut hands {
                    hand.link(&mut pair, true);
                }
                let run = |pair: &mut Pair,
                           hands: &mut [Scanner<'_>; 2],
                           times: std::ops::Range<u32>,
                           rows: [&[u8]; 2]| {
                    for t in times {
                        for (hand, keys) in hands.iter_mut().zip(rows) {
                            hand.step(pair, t, keys);
                        }
                        turn(pair, events, u64::from(t) * 1000);
                        pair.poll_lighting(events);
                    }
                };
                run(&mut pair, &mut hands, 0..50, [UP, UP]);
                for hand in &mut hands {
                    assert_eq!(pair.pipe(hand.side).state(), State::Connected);
                    assert_eq!(hand.radio.repaint().unwrap().layer(), Some(0));
                }
                reports(io, poll, &[]);
                run(&mut pair, &mut hands, 50..57, [CTRL, UP]);
                run(&mut pair, &mut hands, 57..64, [CTRL, P]);
                reports(io, poll, &[(1, 0), (1, 8)]);
                match interrupted {
                    Loss::Idle => (),
                    Loss::Notified => hands[lost].event(0x4011),
                    Loss::Reading | Loss::LostStatus => hands[lost].start_read(),
                }
                hands[lost].link(&mut pair, false);
                let mut rows = [CTRL, P];
                if !held {
                    rows[lost] = UP;
                }
                let remaining = if lost == 0 { (0, 8) } else { (1, 0) };
                run(&mut pair, &mut hands, 64..64 + gap_ms, rows);
                if gap_ms > 0 {
                    reports(io, poll, &[remaining]);
                }
                hands[lost].link(&mut pair, true);
                let mut resume = 64 + gap_ms;
                match interrupted {
                    Loss::Idle => (),
                    Loss::Reading => hands[lost].drain_old_probe(),
                    Loss::Notified | Loss::LostStatus => {
                        let hand = &mut hands[lost];
                        if matches!(interrupted, Loss::LostStatus) {
                            hand.query(1);
                            hand.spi.complete(&[2, 0x82], |_| panic!()).unwrap();
                            resume += 200;
                            hand.radio
                                .advance(resume, true, || rows[lost].try_into().unwrap());
                            hand.query(4);
                            hand.input(0x8004, &[42; 6]);
                        }
                        turn(&mut pair, events, u64::from(resume) * 1000);
                        hand.read_latched(&mut pair);
                    }
                }
                run(&mut pair, &mut hands, resume..resume + 58, rows);
                assert_eq!(pair.pipe(SIDES[lost]).state(), State::Connected);
                assert_eq!(hands[lost].radio.repaint().unwrap().layer(), Some(0));
                let mut after = Vec::new();
                if gap_ms == 0 {
                    after.push(remaining);
                }
                if held {
                    after.push((1, 8));
                }
                reports(io, poll, &after);
                run(&mut pair, &mut hands, resume + 58..resume + 66, [UP, UP]);
                if held {
                    reports(io, poll, &[(1, 0), (0, 0)]);
                } else {
                    reports(io, poll, &[(0, 0)]);
                }
            });
        }
    }
}

const PORTS: [Port; 2] = [Port::Two, Port::One];

fn pair_over_cable(bridge: &Bridge<'_>, held: bool) -> [Half; 2] {
    let mut halves = SIDES.map(Half::new);
    let address = radio_startup::address();
    for now in 0..=40 {
        bridge.tick(now, [true; 2]);
        if now == 40 {
            assert!(bridge.request_rf_pairing(address));
        }
        for (i, (half, port)) in halves.iter_mut().zip(PORTS).enumerate() {
            assert_eq!(half.rf_address(), None);
            let rows = if held && now >= 30 { [CTRL, P][i] } else { UP };
            cable_scan(half, Some(bridge), port, now, rows);
        }
    }
    assert!(halves.iter().all(|h| h.rf_address() == Some(address)));
    halves
}

fn cable_scan(half: &mut Half, bridge: Option<&Bridge<'_>>, port: Port, now: u32, rows: &[u8]) {
    assert_eq!(
        half.scan(&mut Cable(bridge, port, now), now, rows.try_into().unwrap()),
        bridge.ok_or(Error::Truncated).map(|_| ())
    );
}

fn select(
    pair: &mut Pair,
    selector: &mut Selector,
    events: &Events,
    t: u32,
    connectors: [bool; 2],
) {
    let signals = Signals {
        rf_started: true,
        usb_ready: true,
        wireless_board: true,
        connectors,
        ..Default::default()
    };
    for callback in pair
        .step(events, selector, u64::from(t) * 1000, signals)
        .callbacks
    {
        callback.unwrap();
    }
    pair.poll_lighting(events);
}

#[test]
fn explicit_cable_pairing_then_radio_typing_share_one_usb_session() {
    for (held, start, still_down) in [(false, 101, false), (true, 101, false)].into_iter().chain(
        [
            42, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 101, 300,
        ]
        .map(|start| (true, start, true)),
    ) {
        session(|io, events, poll| {
            let bridge = Bridge::new(events);
            let mut halves = pair_over_cable(&bridge, held);
            reports(io, poll, if held { &[(1, 0), (1, 8)] } else { &[] });
            bridge.tick(41, [false; 2]);
            assert!(!bridge.request_rf_pairing(radio_startup::address()));
            for (i, (half, port)) in halves.iter_mut().zip(PORTS).enumerate() {
                cable_scan(half, None, port, 41, if held { [CTRL, P][i] } else { UP });
            }
            let mut pair = Pair::new(Release::LatchedLoss);
            let mut selector = Selector::new(false);
            let [left, right] = &mut halves;
            let mut hands = [Scanner::new(left, Left), Scanner::new(right, Right)];
            let mut joined = None;
            for t in 42..start + 84 {
                bridge.tick(t, [false; 2]);
                if t == start {
                    for hand in &mut hands {
                        hand.link(&mut pair, true);
                    }
                }
                if t >= start {
                    let elapsed = t - start;
                    let ctrl = if still_down && elapsed < 38 || (50..74).contains(&elapsed) {
                        CTRL
                    } else {
                        UP
                    };
                    let p = if still_down && elapsed < 30 || (58..66).contains(&elapsed) {
                        P
                    } else {
                        UP
                    };
                    hands[0].step(&mut pair, t, ctrl);
                    hands[1].step(&mut pair, t, p);
                }
                select(&mut pair, &mut selector, events, t, [false; 2]);
                if joined.is_none()
                    && SIDES
                        .iter()
                        .all(|&side| pair.pipe(side).state() == State::Connected)
                {
                    joined = Some(t);
                }
                if t == 89 && held && start >= 90 {
                    reports(io, poll, &[]);
                }
                if t == 90 && held && start >= 90 {
                    reports(io, poll, &[(1, 0), (0, 0)]);
                }
                if t == start + 49 {
                    if held && start < 90 {
                        if start == 42 {
                            assert!(joined.unwrap() < 90);
                        }
                        reports(io, poll, &[(1, 0), (0, 0)]);
                    } else {
                        reports(io, poll, &[]);
                    }
                }
            }
            assert!(joined.is_some());
            assert!(PORTS.iter().all(|&port| bridge.connected(port).is_none()));
            reports(io, poll, &[(1, 0), (1, 8), (1, 0), (0, 0)]);
        });
    }
}

#[test]
fn either_socket_can_keep_typing_while_the_other_hand_switches_to_radio() {
    for mobile in 0..2 {
        for start in [42, 101] {
            session(|io, events, poll| {
                let bridge = Bridge::new(events);
                let mut halves = pair_over_cable(&bridge, true);
                reports(io, poll, &[(1, 0), (1, 8)]);
                let mut pins = [true; 2];
                pins[PORTS[mobile].index()] = false;
                let fixed = 1 - mobile;
                let [left, right] = &mut halves;
                let (radio, wired) = if mobile == 0 {
                    (left, right)
                } else {
                    (right, left)
                };
                let down = [CTRL, P];
                bridge.tick(41, pins);
                cable_scan(radio, None, PORTS[mobile], 41, down[mobile]);
                cable_scan(wired, Some(&bridge), PORTS[fixed], 41, down[fixed]);
                let mut hand = Scanner::new(radio, SIDES[mobile]);
                let mut pair = Pair::new(Release::LatchedLoss);
                let mut selector = Selector::new(false);
                for t in 42..185 {
                    bridge.tick(t, pins);
                    let ctrl = if t < 145 || (151..175).contains(&t) {
                        CTRL
                    } else {
                        UP
                    };
                    let p = if t < 137 || (159..167).contains(&t) {
                        P
                    } else {
                        UP
                    };
                    let rows = [ctrl, p];
                    cable_scan(wired, Some(&bridge), PORTS[fixed], t, rows[fixed]);
                    if t == start {
                        hand.link(&mut pair, true);
                    }
                    if t >= start {
                        hand.step(&mut pair, t, rows[mobile]);
                    }
                    select(&mut pair, &mut selector, events, t, pins);
                    if t == 120 {
                        let remaining = if mobile == 0 { (0, 8) } else { (1, 0) };
                        if start == 42 {
                            reports(io, poll, &[]);
                        } else {
                            reports(io, poll, &[remaining]);
                        }
                        assert_eq!(pair.pipe(SIDES[mobile]).state(), State::Connected);
                        assert_eq!(bridge.connected(PORTS[mobile]), None);
                        assert_eq!(bridge.connected(PORTS[fixed]), Some(SIDES[fixed]));
                    }
                    if t == 150 {
                        if start == 42 {
                            reports(io, poll, &[(1, 0), (0, 0)]);
                        } else {
                            reports(io, poll, &[(0, 0)]);
                        }
                    }
                }
                reports(io, poll, &[(1, 0), (1, 8), (1, 0), (0, 0)]);
            });
        }
    }
}

#[test]
fn a_fresh_press_during_the_gap_is_not_part_of_the_old_shortcut() {
    for fresh in 0..2 {
        session(|io, events, poll| {
            let bridge = Bridge::new(events);
            let mut halves = pair_over_cable(&bridge, true);
            reports(io, poll, &[(1, 0), (1, 8)]);
            let down = [CTRL, P];
            bridge.tick(41, [false; 2]);
            for i in 0..2 {
                cable_scan(&mut halves[i], None, PORTS[i], 41, down[i]);
            }
            let [left, right] = &mut halves;
            let mut hands = [Scanner::new(left, Left), Scanner::new(right, Right)];
            let mut pair = Pair::new(Release::LatchedLoss);
            let mut selector = Selector::new(false);
            for t in 42..154 {
                bridge.tick(t, [false; 2]);
                for (i, hand) in hands.iter_mut().enumerate() {
                    if t == 120 {
                        hand.link(&mut pair, true);
                    }
                    let released = t >= 145 || (i == fresh && (95..110).contains(&t));
                    hand.step(&mut pair, t, if released { UP } else { down[i] });
                }
                select(&mut pair, &mut selector, events, t, [false; 2]);
                if t == 119 {
                    reports(io, poll, &[(1, 0), (0, 0)]);
                }
                if t == 144 {
                    reports(io, poll, &[[(1, 0), (0, 8)][fresh]]);
                }
            }
            reports(io, poll, &[(0, 0)]);
        });
    }
}

#[test]
fn repeated_cable_switches_keep_one_ctrl_p_and_one_release() {
    session(|io, events, poll| {
        let bridge = Bridge::new(events);
        let mut pair = Pair::new(Release::LatchedLoss);
        let mut selector = Selector::new(false);
        let mut halves = SIDES.map(radio_startup::paired);
        let [left, right] = &mut halves;
        let mut hands = [Scanner::new(left, Left), Scanner::new(right, Right)];
        for hand in &mut hands {
            hand.link(&mut pair, true);
        }
        let keys = [CTRL, P];
        for t in 0..840 {
            let cable = (140..740).contains(&t) && (t - 140) % 200 < 80;
            bridge.tick(t, [cable; 2]);
            for (i, hand) in hands.iter_mut().enumerate() {
                let rows = if (100 + i as u32 * 10..800 - i as u32 * 10).contains(&t) {
                    keys[i]
                } else {
                    UP
                };
                if cable {
                    cable_scan(hand.radio.cable(), Some(&bridge), PORTS[i], t, rows);
                    assert!(!hand.radio.transmit(|_| panic!()).unwrap());
                } else {
                    if matches!(t, 220 | 420 | 620) {
                        cable_scan(hand.radio.cable(), None, PORTS[i], t, rows);
                        hand.radio.resume(t).unwrap();
                    }
                    hand.step(&mut pair, t, rows);
                }
            }
            select(&mut pair, &mut selector, events, t, [cable; 2]);
            match t {
                130 => reports(io, poll, &[(1, 0), (1, 8)]),
                210 | 410 | 610 => {
                    for (i, hand) in hands.iter_mut().enumerate() {
                        assert_eq!(bridge.connected(PORTS[i]), Some(hand.side));
                        assert_eq!(hand.radio.cable().lights().layer(), Some(0));
                    }
                    reports(io, poll, &[]);
                }
                330 | 530 | 730 => {
                    for hand in &mut hands {
                        assert_eq!(pair.pipe(hand.side).state(), State::Connected);
                        assert_eq!(hand.radio.repaint().unwrap().layer(), Some(0));
                    }
                    reports(io, poll, &[]);
                }
                _ => (),
            }
        }
        reports(io, poll, &[(1, 0), (0, 0)]);
    });
}

#[test]
fn changing_pairing_over_cable_prevents_resuming_the_old_radio() {
    change_pairing(true);
}

#[test]
fn changing_pairing_without_a_restart_waits_for_role_selection() {
    change_pairing(false);
}

fn change_pairing(restart: bool) {
    session(|io, events, poll| {
        let bridge = Bridge::new(events);
        let mut halves = SIDES.map(radio_startup::paired);
        let [left, right] = &mut halves;
        let mut hands = [Scanner::new(left, Left), Scanner::new(right, Right)];
        let address = rf::Address::new(0xaabbccdd).unwrap();
        for hand in &mut hands {
            hand.event(0x4012);
        }
        for t in 0..=40 {
            bridge.tick(t, [true; 2]);
            if t == 40 {
                assert!(bridge.request_rf_pairing(address));
            }
            for (hand, port) in hands.iter_mut().zip(PORTS) {
                cable_scan(hand.radio.cable(), Some(&bridge), port, t, UP);
            }
        }
        for hand in &mut hands {
            assert_eq!(hand.radio.cable().rf_address(), Some(address));
            assert_eq!(hand.radio.resume(41), Err(Error::UnexpectedDevice));
            assert!(!hand.radio.transmit(|_| panic!()).unwrap());
            if restart {
                hand.input(0x4001, &[]);
                assert_eq!(hand.radio.pipe(), Pipe::Restarted);
            }
            assert!(hand.radio.cable().online());
        }
        bridge.tick(42, [false; 2]);
        for (hand, port) in hands.iter_mut().zip(PORTS) {
            let half = hand.radio.cable();
            cable_scan(half, None, port, 42, UP);
            assert_eq!(half.rf_address(), Some(address));
        }
        let mut hands = if restart {
            drop(hands);
            let [left, right] = &mut halves;
            [Scanner::new(left, Left), Scanner::new(right, Right)]
        } else {
            hands.map(|hand| hand.reconfigure(address, 42))
        };
        let mut pair = Pair::new(Release::LatchedLoss);
        let mut selector = Selector::new(false);
        for hand in &mut hands {
            hand.link(&mut pair, true);
        }
        for t in 43..150 {
            bridge.tick(t, [false; 2]);
            hands[0].step(
                &mut pair,
                t,
                if (100..130).contains(&t) { CTRL } else { UP },
            );
            hands[1].step(&mut pair, t, if (110..120).contains(&t) { P } else { UP });
            select(&mut pair, &mut selector, events, t, [false; 2]);
        }
        reports(io, poll, &[(1, 0), (1, 8), (1, 0), (0, 0)]);
    });
}

#[test]
fn returning_to_either_socket_during_a_radio_read_preserves_the_key_and_restores_lighting() {
    for (i, side) in SIDES.into_iter().enumerate() {
        for loss_ms in [None, Some(410), Some(360)] {
            session(|io, events, poll| {
                let bridge = Bridge::new(events);
                let mut pair = Pair::new(Release::LatchedLoss);
                let mut selector = Selector::new(false);
                let mut half = radio_startup::paired(side);
                let port = PORTS[i];
                let mut pins = [false; 2];
                let down = [CTRL, P][i];
                let held = [(1, 0), (0, 8)][i];
                let mut hand = Scanner::new(&mut half, side);
                hand.link(&mut pair, true);
                for t in 0..360 {
                    bridge.tick(t, pins);
                    hand.step(&mut pair, t, if t < 350 { UP } else { down });
                    select(&mut pair, &mut selector, events, t, pins);
                }
                assert_eq!(hand.radio.repaint().unwrap().layer(), Some(0));
                reports(io, poll, &[held]);
                hand.start_read();
                hand.radio.cable();
                pins[port.index()] = true;
                for t in 360..430 {
                    if Some(t) == loss_ms {
                        hand.link(&mut pair, false);
                    }
                    bridge.tick(t, pins);
                    cable_scan(
                        hand.radio.cable(),
                        Some(&bridge),
                        port,
                        t,
                        if t < 418 { down } else { UP },
                    );
                    select(&mut pair, &mut selector, events, t, pins);
                    if t == 417 {
                        assert_eq!(pair.pipe(side).state(), State::Detached);
                        assert_eq!(bridge.connected(port), Some(side));
                        assert_eq!(hand.radio.cable().lights().layer(), Some(0));
                        assert_eq!(hand.radio.resume(t), Err(Error::UnexpectedCommand));
                        reports(io, poll, &[]);
                    }
                    assert!(!hand.radio.transmit(|_| panic!()).unwrap());
                }
                reports(io, poll, &[(0, 0)]);
                pins[port.index()] = false;
                bridge.tick(430, pins);
                cable_scan(hand.radio.cable(), None, port, 430, UP);
                hand.radio.resume(430).unwrap();
                if loss_ms.is_some() {
                    assert_eq!(hand.radio.pipe(), Pipe::Down);
                    hand.link(&mut pair, true);
                }
                hand.drain_old_probe();
                for t in 431..520 {
                    bridge.tick(t, pins);
                    hand.step(
                        &mut pair,
                        t,
                        if (490..505).contains(&t) { down } else { UP },
                    );
                    select(&mut pair, &mut selector, events, t, pins);
                }
                assert_eq!(pair.pipe(side).state(), State::Connected);
                assert_eq!(hand.radio.repaint().unwrap().layer(), Some(0));
                reports(io, poll, &[held, (0, 0)]);
            });
        }
    }
}
