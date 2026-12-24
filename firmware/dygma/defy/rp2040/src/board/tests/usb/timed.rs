use super::*;
use dygma_neuron_wireless::rf_session::{self, Gateway};
use std::{
    env,
    future::poll_fn,
    io::{Read, Write},
    process::{Command, Stdio},
    string::ToString,
    task::{Context, Poll, Waker},
};

struct Air {
    ms: u32,
    buses: [Bus; 2],
    irq: [interrupts::Interrupts; 2],
    stops: u32,
    end: u32,
}

struct Link<'a>(&'a RefCell<Air>);

impl Gateway for Link<'_> {
    type Shutdown = Self;

    fn exchange(&mut self, pair: &mut Pair) -> [Result<(), u32>; 2] {
        let mut air = self.0.borrow_mut();
        let Air { ms, buses, irq, .. } = &mut *air;
        for i in 0..2 {
            buses[i].gateway(pair, SIDES[i], *ms * 1000, &mut irq[i]);
        }
        [Ok(()); 2]
    }

    fn flush(
        &mut self,
        side: Side,
        pipe: &mut dygma_neuron_wireless::connection::rf::Pipe,
    ) -> Result<(), u32> {
        let i = usize::from(side == Side::Right);
        let Air { ms, buses, irq, .. } = &mut *self.0.borrow_mut();
        buses[i].flush(pipe, *ms * 1000, &mut irq[i]);
        Ok(())
    }

    fn stop(self) -> Result<Self, u32> {
        assert_eq!(self.0.borrow().ms, self.0.borrow().end);
        Ok(self)
    }

    fn poll_stop(state: &mut Self) {
        state.0.borrow_mut().stops += 1;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Start {
    Cold,
    Warm,
    ConnectHeld,
    ConnectReleased,
    ConnectRetap,
    Boundary(u32, Option<u32>),
    Bounce(u32, Contact),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Contact {
    Held,
    Released,
}

#[test]
#[ignore = "needs the mixed ARM scanner from cargo xtask scanner-budget --monitor"]
fn handshake_bounce() {
    for (delay, fragment) in REPLIES {
        let join = expected_join(delay);
        for side in SIDES {
            for edge in join - 6..=join + 6 {
                for contact in [Contact::Held, Contact::Released] {
                    run(delay, fragment, Some(side), Start::Bounce(edge, contact));
                }
            }
        }
    }
}

#[test]
#[ignore = "needs the mixed ARM scanner from cargo xtask scanner-budget --monitor"]
fn handshake_releases() {
    for (delay, fragment) in REPLIES {
        let join = expected_join(delay);
        for side in SIDES {
            for release in join - 6..=join + 6 {
                for second in [None, Some(release), Some(140)] {
                    run(
                        delay,
                        fragment,
                        Some(side),
                        Start::Boundary(release, second),
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "needs the mixed ARM scanner from cargo xtask scanner-budget --monitor"]
fn timed_arm_scanners() {
    for (delay, fragment) in REPLIES {
        for wired in [Some(Side::Left), Some(Side::Right), None] {
            if wired.is_some() {
                run(delay, fragment, wired, Start::ConnectRetap);
                run(delay, fragment, wired, Start::ConnectReleased);
                run(delay, fragment, wired, Start::ConnectHeld);
            }
            run(delay, fragment, wired, Start::Warm);
            run(delay, fragment, wired, Start::Cold);
        }
    }
}

fn expected_join(delay: u32) -> u32 {
    if delay == 350 { 112 } else { 108 }
}

fn boundary_reports(
    side: Side,
    first: u32,
    release: u32,
    release_report: u32,
    second: Option<u32>,
) -> Vec<(u32, u8, u8)> {
    let ctrl = (1, 0);
    let p = (0, 8);
    let ((modifier, key), (other_mod, other_key)) = match side {
        Side::Left => (ctrl, p),
        Side::Right => (p, ctrl),
    };
    let mut reports = Vec::new();
    match second {
        Some(end) if release >= first => {
            reports.extend([(first, 1, 0), (first, 1, 8)]);
            if release == end {
                reports.push((release_report, 1, 0));
            } else {
                reports.push((release_report, other_mod, other_key));
            }
            reports.push((end + 5, 0, 0));
        }
        Some(end) if end >= first => {
            reports.extend([
                (first.max(release_report), other_mod, other_key),
                (end + 5, 0, 0),
            ]);
        }
        None if release >= first => {
            reports.extend([(first, modifier, key), (release_report, 0, 0)]);
        }
        _ => {}
    }
    reports.extend([(169, modifier, key), (210, 0, 0)]);
    reports
}

fn run(delay: u32, fragment: usize, wired: Option<Side>, startup: Start) {
    replay_session::<true>(delay, fragment, wired, startup);
}

#[test]
#[ignore = "needs the mixed ARM scanner from cargo xtask scanner-budget --monitor"]
fn continuous_arm_scanners() {
    for (delay, fragment) in REPLIES {
        replay_session::<false>(delay, fragment, None, Start::Cold);
    }
}

fn replay_session<const TIMED: bool>(
    delay: u32,
    fragment: usize,
    wired: Option<Side>,
    startup: Start,
) {
    let end = if TIMED { 10000 } else { 10200 };
    let warm = startup != Start::Cold;
    let connect_ms = match startup {
        Start::Cold | Start::Warm => 0,
        Start::ConnectHeld
        | Start::ConnectReleased
        | Start::ConnectRetap
        | Start::Boundary(..)
        | Start::Bounce(..) => 80,
    };
    let mode = match wired {
        None if !TIMED => "continuous",
        None => "timed",
        Some(Side::Left) if startup == Start::ConnectRetap => "wake-left",
        Some(Side::Right) if startup == Start::ConnectRetap => "wake-right",
        Some(Side::Left) if startup == Start::ConnectReleased => "released-left",
        Some(Side::Right) if startup == Start::ConnectReleased => "released-right",
        Some(Side::Left) if warm => "fallback-left",
        Some(Side::Right) if warm => "fallback-right",
        Some(Side::Left) => "timed-right",
        Some(Side::Right) => "timed-left",
    };
    let mut pins = [false; 2];
    let cable = SIDES.iter().position(|&side| Some(side) == wired);
    if let Some(i) = cable {
        pins[PORTS[i].index()] = true;
    }
    let cable_id = cable.map(|hand| 3 + hand);
    let (wireless, lost_release, final_key) = match wired {
        Some(Side::Right) => (0, 320, (1, 0)),
        _ => (1, 295, (0, 8)),
    };
    let mut child = Command::new("uv")
        .args(["run", "layout/rf_peer.py"])
        .arg(env::var_os("DEFY_SCANNER_WORK").unwrap())
        .args(["0", mode, "240", "3000", "2970"])
        .args(
            match startup {
                Start::Boundary(ms, second) => [Some(ms), second],
                Start::Bounce(ms, _) => [Some(ms), Some(150)],
                _ => [None, None],
            }
            .into_iter()
            .flatten()
            .map(|ms| ms.to_string()),
        )
        .args(match startup {
            Start::Bounce(_, Contact::Held) => Some("held"),
            Start::Bounce(_, Contact::Released) => Some("released"),
            _ => None,
        })
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = child.stdout.as_mut().unwrap();
    let output = child.stdin.as_mut().unwrap();
    let air = RefCell::new(Air {
        ms: 0,
        buses: [1, 2].map(|pipe| Bus::new(pipe, delay, fragment)),
        irq: Default::default(),
        stops: 0,
        end,
    });
    if warm {
        for (i, bus) in air.borrow_mut().buses.iter_mut().enumerate() {
            bus.running_at_boot = true;
            if cable == Some(i) {
                bus.refuse_disable = true;
            } else {
                bus.busy_roles = 2;
            }
        }
    }
    air.borrow_mut().buses[0].voltage = Some(3850);
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let bridge = Bridge::new(&events);
    let mut device = Usb::new([1, 2], &events, &io);
    let mut settings = Configuration::new();
    let model = settings.model_mut();
    model.set_keys(64, &[0xe0]).unwrap();
    model.set_keys(29, &[19]).unwrap();
    if let Start::Boundary(_, Some(_)) | Start::Bounce(..) = startup {
        model.set_keys(18, &[19]).unwrap();
        model.set_keys(79, &[0xe0]).unwrap();
    }
    sleep::idle(model);
    let mut keyboard = pin!(async {
        if TIMED {
            device.run_keyboard_only(driver, &mut settings).await;
        } else {
            device.run_with(driver, &mut settings).await;
        }
    });
    let now = || air.borrow().ms;
    let connected = || {
        if now() >= connect_ms {
            pins
        } else {
            [false; 2]
        }
    };
    let mut last = None;
    let io_task = pin!(poll_fn(|cx| {
        if last.replace(now()) != Some(now()) {
            bridge.tick(now(), connected());
        }
        if !TIMED && now() == end {
            return Poll::Ready(());
        }
        keyboard.as_mut().poll(cx)
    }));
    let wait = || {
        let before = now();
        let clock = &now;
        poll_fn(move |_| {
            if before == clock() {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        })
    };
    let mut session = pin!(rf_session::serve::<TIMED, _, _>(
        &events,
        Link(&air),
        || u64::from(now()) * 1000,
        || (true, connected()),
        wait,
        io_task,
    ));
    io.set_vbus(true);
    drain(session.as_mut());
    io.event(Event::Reset);
    io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
    io.setup([0, 9, 1, 0, 0, 0, 0, 0], &[]);
    drain(session.as_mut());
    for id in [1, 3, 2, 4] {
        let frame = io.recv(0x81).unwrap();
        assert_eq!(frame[0], id);
        assert!(frame[1..].iter().all(|b| *b == 0));
    }
    let mut reports = Vec::new();
    let mut elapsed = 0;
    let mut joined = None;
    loop {
        let mut header = [0; 6];
        if input.read(&mut header[..1]).unwrap() == 0 {
            break;
        }
        input.read_exact(&mut header[1..]).unwrap();
        let us = u32::from_le_bytes(header[..4].try_into().unwrap());
        let i = usize::from(header[4]);
        let len = usize::from(header[5]);
        let mut reply = Vec::new();
        if i == 2 {
            assert_eq!(us, elapsed * 1000);
            air.borrow_mut().ms = elapsed;
            if let Some(i) = cable
                && joined.is_none()
                && bridge.connected(PORTS[i]) == wired
            {
                joined = Some(elapsed);
            }
            if matches!(elapsed, 450 | 1300 | 9900 | 10180) {
                for (i, port) in PORTS.into_iter().enumerate() {
                    assert_eq!(
                        bridge.connected(port),
                        wired.filter(|&side| side == SIDES[i])
                    );
                }
                let battery = events.registration_telemetry();
                let mut levels = [Some(51), Some(64)];
                if let Some(i) = cable.filter(|_| warm) {
                    levels[i] = None;
                }
                assert_eq!([battery.left.level, battery.right.level], levels);
            }
            if elapsed == lost_release {
                air.borrow_mut().buses[wireless].drop_keys = Some([0; 5]);
            }
            drain(session.as_mut());
            keyboard_reports(&io, elapsed, &mut reports);
            elapsed += 1;
        } else if len == 0 {
            reply = if i < 2 {
                air.borrow_mut().buses[i].select(18, us)
            } else if Some(i) == cable_id && us >= connect_ms * 1000 {
                let mut frame = [255; MAX_TRANSFER];
                let n = bridge.response(PORTS[i - 3], &mut frame);
                frame[..n].to_vec()
            } else {
                vec![255; 2]
            };
        } else {
            let mut data = vec![0; len];
            input.read_exact(&mut data).unwrap();
            if i < 2 {
                let Air { buses, irq, .. } = &mut *air.borrow_mut();
                buses[i].release(18, us, &data, &mut irq[i]);
            } else if Some(i) == cable_id && us >= connect_ms * 1000 {
                bridge.transfer(PORTS[i - 3], us / 1000, &data).unwrap();
            }
        }
        for pin in &mut air.borrow_mut().irq {
            output
                .write_all(&pin.pulse.take().unwrap_or(u32::MAX).to_le_bytes())
                .unwrap();
        }
        output.write_all(&[reply.len() as u8]).unwrap();
        output.write_all(&reply).unwrap();
    }
    assert!(child.wait().unwrap().success());
    if let Start::Bounce(ms, contact) = startup {
        assert_eq!(elapsed, 235);
        assert_eq!(joined, Some(expected_join(delay)));
        let first = expected_join(delay) + 2;
        let expected = match contact {
            Contact::Held => {
                let ready = if ms < first { first.max(ms + 9) } else { first };
                boundary_reports(wired.unwrap(), ready, 140, 145, Some(150))
            }
            Contact::Released => boundary_reports(wired.unwrap(), first, ms, ms + 8, Some(150)),
        };
        assert_eq!(
            reports, expected,
            "{wired:?} delay {delay} edge {ms} {contact:?}"
        );
        return;
    }
    if let Start::Boundary(ms, second) = startup {
        assert_eq!(elapsed, 235);
        let join = expected_join(delay);
        assert_eq!(joined, Some(join));
        let expected = boundary_reports(wired.unwrap(), join + 2, ms, ms + 5, second);
        assert_eq!(
            reports, expected,
            "{wired:?} delay {delay} release {ms} second {second:?}"
        );
        return;
    }
    assert_eq!(elapsed, end);
    for ms in elapsed..=end + 50 {
        air.borrow_mut().ms = ms;
        let result = session
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        keyboard_reports(&io, ms, &mut reports);
        if ms == end + 50 {
            let Poll::Ready(Ok(detail)) = result else {
                panic!("RF trial failed {result:?}")
            };
            if !TIMED {
                assert_eq!(detail, 0);
                break;
            }
            let counts = dygma_device::defy::trial::rf_typing::decode(detail).unwrap();
            std::eprintln!(
                "RF trial {mode} warm={warm} cable={connect_ms} joined={joined:?} {delay} us {counts:?} {reports:?}"
            );
            assert_eq!(
                counts,
                SIDES.map(|side| if wired == Some(side) { 0 } else { 17 })
            );
        } else {
            assert!(result.is_pending());
        }
    }
    assert_eq!(air.borrow().stops, 50);
    for bus in &air.borrow().buses {
        assert_eq!(bus.disables, usize::from(warm));
        assert_eq!(bus.busy_roles, 0);
        if bus.refuse_disable {
            assert_eq!(bus.opens, 0);
        }
    }
    assert!(air.borrow().buses[wireless].drop_keys.is_none());
    let mut expected = Vec::new();
    if let Some(side) = wired.filter(|_| warm) {
        let (modifier, key) = match side {
            Side::Left => (1, 0),
            Side::Right => (0, 8),
        };
        match startup {
            Start::ConnectRetap => {
                assert!((165..=185).contains(&joined.unwrap()));
                expected.extend([(165, modifier, key), (205, 0, 0)]);
            }
            Start::ConnectReleased => {
                assert!((91..=210).contains(&joined.unwrap()));
            }
            Start::ConnectHeld => {
                let ready = joined.unwrap();
                assert!((connect_ms..=connect_ms + 40).contains(&ready));
                expected.extend([(ready, modifier, key), (140, 0, 0)]);
            }
            Start::Warm => expected.extend([(5, modifier, key), (140, 0, 0)]),
            Start::Cold | Start::Boundary(..) | Start::Bounce(..) => unreachable!(),
        }
    }
    for start in [240, 2650, 3100] {
        expected.extend([
            (start, 1, 0),
            (start + 30, 1, 8),
            (start + 55, 1, 0),
            (start + 80, 0, 0),
        ]);
    }
    let (modifier, key) = final_key;
    expected.extend([
        (9980, modifier, key),
        (if TIMED { 10000 } else { 10100 }, 0, 0),
    ]);
    assert_eq!(reports.len(), expected.len());
    for ((ms, m, k), (start, a, b)) in reports.into_iter().zip(expected) {
        assert_eq!((m, k), (a, b));
        assert!((start..=start + 20).contains(&ms));
        if start == lost_release {
            assert!(ms <= start + 7);
        } else if start == 10000 {
            assert_eq!(ms, start);
        }
    }
}
