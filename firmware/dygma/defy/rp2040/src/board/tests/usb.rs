use super::*;
use crate::{
    coprocessor::{Frame, StartupState},
    radio::{Pipe, Radio},
};
use dygma_neuron_wireless::{
    Events, Usb,
    bridge::Bridge,
    connection::{
        Selector, Signals,
        link::{CONNECTED, State},
        rf::{Pair, Release},
    },
};
use dygma_protocol::{MAX_RF_SIZE, Side, spi::MAX_TRANSFER};
use embassy_usb::driver::Event;
use keyboard_settings::Configuration;
use std::{pin::pin, vec};
use usb_sim::{Io, MockDriver, drain};

mod arm;
mod backlog;
mod bus;
#[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
mod contained;
mod delivery;
#[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
mod docked;
mod faults;
mod final_release;
mod lighting;
mod loss;
mod mixed;
mod restart;
mod sleep;
#[cfg(feature = "timed-replay")]
mod timed;
mod timing;
pub(super) use bus::Bus;

const DOWN: [[u8; 5]; 2] = [[0, 0, 0, 0, 1], [0, 4, 0, 0, 0]];
const SHIFT: [[u8; 5]; 2] = [[0, 0, 0, 0, 128], [0, 0, 1, 0, 0]];
const SIDES: [Side; 2] = [Side::Left, Side::Right];
const PORTS: [Socket; 2] = [Socket::Two, Socket::One];
const START_MS: u32 = 40;
const REPLIES: [(u32, usize); 3] = [(0, crate::coprocessor::MAX_FRAME), (100, 11), (350, 5)];

fn session(
    delay: u32,
    fragment: usize,
    configure: fn(&mut keyboard_settings::Model),
    test: impl FnOnce(&Io, &mut Rig<'_>, &mut dyn FnMut()),
) {
    session_from(delay, fragment, START_MS, configure, test)
}

/// Both halves run on RF until USB is configured at `usb_ms`.
fn session_from(
    delay: u32,
    fragment: usize,
    usb_ms: u32,
    configure: fn(&mut keyboard_settings::Model),
    test: impl FnOnce(&Io, &mut Rig<'_>, &mut dyn FnMut()),
) {
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut usb = Usb::new([0x89abcdef, 0x1234567], &events, &io);
    let mut settings = Configuration::new();
    let model = settings.model_mut();
    model.set_keys(64, &[0xe0]).unwrap();
    model.set_keys(29, &[19]).unwrap();
    model.set_keys(71, &[0xe1]).unwrap();
    model.set_keys(47, &[0xe5]).unwrap();
    configure(model);
    let mut device = pin!(usb.run_with(driver, &mut settings));
    let mut poll = || drain(device.as_mut());
    let mut halves = SIDES.map(|side| Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]));
    let mut rig = Rig {
        bridge: Bridge::new(&events),
        events: &events,
        pair: Pair::new(Release::LatchedLoss),
        selector: Selector::new(false),
        connections: [0; 2],
        samples: [0; 2],
        hands: halves
            .each_mut()
            .map(|half| Hand::boot(half, delay, fragment)),
    };
    for now in START_MS..usb_ms {
        rig.tick(now, 0, [[0; 5]; 2]);
    }
    io.set_vbus(true);
    poll();
    io.event(Event::Reset);
    io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
    io.setup([0, 9, 1, 0, 0, 0, 0, 0], &[]);
    poll();
    assert_eq!(io.control(), Some(Ok(vec![])));
    assert_eq!(io.control(), Some(Ok(vec![])));
    for (id, len) in [(1, 30), (3, 9), (2, 6), (4, 2)] {
        let mut packet = vec![0; len];
        packet[0] = id;
        assert_eq!(io.recv(0x81), Some(packet));
    }
    test(&io, &mut rig, &mut poll);
}

struct Rig<'a> {
    events: &'a Events,
    bridge: Bridge<'a>,
    pair: Pair,
    selector: Selector,
    connections: [usize; 2],
    samples: [usize; 2],
    hands: [Hand<'a>; 2],
}

impl Rig<'_> {
    fn tick(&mut self, now: u32, mask: u8, rows: [[u8; 5]; 2]) {
        let mut pins = [false; 2];
        for (i, port) in PORTS.iter().enumerate() {
            pins[port.index()] = mask & (1 << i) != 0;
        }
        self.bridge.tick(now, pins);
        for (i, hand) in self.hands.iter_mut().enumerate() {
            hand.tick(
                now,
                &mut self.pair,
                &self.bridge,
                pins[PORTS[i].index()],
                rows[i],
            );
        }
        self.step(now, pins);
    }

    fn step(&mut self, now: u32, pins: [bool; 2]) {
        let signals = Signals {
            rf_started: true,
            usb_ready: self.events.online(),
            wireless_board: true,
            connectors: pins,
            ..Default::default()
        };
        let turn = self.pair.step(
            self.events,
            &mut self.selector,
            u64::from(now) * 1000,
            signals,
        );
        for (i, result) in turn.callbacks.into_iter().enumerate() {
            let command = result.unwrap();
            self.connections[i] += usize::from(command == Some(CONNECTED));
            self.samples[i] += usize::from(matches!(command, Some(40 | 41)));
        }
        self.pair.poll_lighting(self.events);
    }

    fn connected(&mut self, mask: u8) {
        for (i, port) in PORTS.iter().enumerate() {
            if mask & (1 << i) != 0 {
                assert_eq!(self.bridge.connected(*port), Some(SIDES[i]));
            } else {
                assert_eq!(self.bridge.connected(*port), None);
                assert_eq!(self.pair.pipe(SIDES[i]).state(), State::Connected);
            }
        }
    }
}

struct Hand<'a> {
    driver: Driver<Model, Radio<'a>>,
    scheduler: idle::Scheduler,
    detector: Option<idle::Detector>,
    #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
    contained: bool,
    index: usize,
}

impl<'a> Hand<'a> {
    fn bus(&mut self) -> &mut Bus {
        self.driver.matrix.0.regs.bus.as_mut().unwrap()
    }

    fn boot(half: &'a mut Half, delay: u32, fragment: usize) -> Self {
        let index = usize::from(half.side == Side::Right);
        let mut driver = Driver::new(Model::new(Default::default(), index != 0), 37).unwrap();
        driver.matrix.0.enable_strip(64).unwrap();
        let mut driver = driver.switch(|_| half.start_radio(0, 2, 200).unwrap());
        let regs = &mut driver.matrix.0.regs;
        regs.bus = Some(Bus::new(index as u8 + 1, delay, fragment));
        regs.us.set(ORIGIN - 1);
        let mut scheduler = driver.scheduler();
        for _ in 0..10_000 {
            driver.cycle(&mut scheduler).unwrap();
            if driver.half.outcome().is_some() {
                break;
            }
            let regs = &mut driver.matrix.0.regs;
            if let Some(wake) = regs.bus.as_mut().unwrap().sleep.take() {
                regs.us.set(wake);
            }
        }
        assert_eq!(driver.half.outcome(), Some(StartupState::Ready));
        assert!(driver.matrix.0.regs.us.get().wrapping_sub(ORIGIN) < START_MS * 1000);
        Self {
            driver: driver.switch(|setup| setup.finish().unwrap()),
            scheduler,
            detector: None,
            #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
            contained: false,
            index,
        }
    }

    fn cable(&mut self, now: u32, plugged: bool) {
        let driver = &mut self.driver;
        if driver.half.parked == plugged {
            return;
        }
        let port = &mut driver.matrix.0;
        let bus = port.regs.bus.as_mut().unwrap();
        bus.sleep = None;
        if plugged {
            driver.half.cable();
        } else {
            if port.regs.selected == Some(NEURON) {
                port.shift = None;
                port.set(NEURON, true);
                port.regs.bus.as_mut().unwrap().sent = None;
            }
            let half = driver.half.cable();
            if matches!(half.step, Step::Idle) {
                half.begin(now).unwrap();
            }
            assert_eq!(
                half.advance(|_| Err(Error::Truncated)),
                Err(Error::Truncated)
            );
            driver.half.resume(now).unwrap();
            port.regs.bus.as_mut().unwrap().cable = None;
        }
    }

    fn tick(
        &mut self,
        now: u32,
        pair: &mut Pair,
        bridge: &Bridge<'_>,
        plugged: bool,
        rows: [u8; 5],
    ) {
        let start = ORIGIN.wrapping_add(now * 1000);
        let port = PORTS[self.index];
        let regs = &mut self.driver.matrix.0.regs;
        if start.wrapping_sub(regs.us.get()) < 1 << 31 {
            regs.us.set(start);
        }
        if self.detector.is_none() {
            self.cable(now, plugged);
        }
        let regs = &mut self.driver.matrix.0.regs;
        let bus = regs.bus.as_mut().unwrap();
        bus.rows = rows;
        bus.gateway(pair, SIDES[self.index], start, &mut regs.irq);
        for _ in 0..2000 {
            let regs = &mut self.driver.matrix.0.regs;
            let bus = regs.bus.as_mut().unwrap();
            if let Some(alarm) = bus.sleep {
                let us = regs.us.get();
                let mut wait = interrupts::until(us, alarm);
                if regs.irq.ready_enabled
                    && let Some(pulse) = regs.irq.pulse
                {
                    wait = wait.min(interrupts::until(us, pulse));
                }
                if regs.irq.columns && rows != [0; 5] {
                    wait = 0;
                    self.scheduler.pressed = true;
                }
                let wake = us.wrapping_add(wait);
                if wake.wrapping_sub(start) >= 1000 {
                    return;
                }
                bus.sleep = None;
                regs.us.set(wake);
                regs.irq.wakes.push(wake);
            }
            if regs.us.get().wrapping_sub(start) >= 1000 {
                return;
            }
            if plugged && regs.selected != Some(NEURON) {
                let mut reply = [255; MAX_TRANSFER];
                let len = bridge.response(port, &mut reply);
                bus.cable = Some(reply[..len].to_vec());
            }
            if self.detector.is_some() && !plugged && regs.selected != Some(NEURON) {
                bus.cable = Some(vec![255; MAX_TRANSFER]);
            }
            if let Some(detector) = &mut self.detector {
                #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
                if self.contained {
                    let mut storage = None;
                    let mut dock = super::super::dock::Session::new(&mut storage, 2, 200);
                    self.driver
                        .contained_cycle(&mut self.scheduler, detector, &mut dock)
                } else {
                    self.driver.mixed_cycle(&mut self.scheduler, detector)
                }
                #[cfg(not(all(feature = "dock-budget", feature = "mixed-budget")))]
                self.driver.mixed_cycle(&mut self.scheduler, detector)
            } else {
                self.driver.cycle(&mut self.scheduler)
            }
            .unwrap_or_else(|err| {
                panic!(
                    "side {:?} at {now} wired {plugged}: {err:?}",
                    SIDES[self.index]
                )
            });
            let bus = self.driver.matrix.0.regs.bus.as_mut().unwrap();
            if let Some(sent) = bus.sent.take() {
                if plugged {
                    bridge.transfer(port, now, &sent).unwrap();
                } else {
                    assert!(self.detector.is_some());
                }
            }
        }
        panic!("scanner did not settle at {now} ms")
    }
}

#[test]
fn scheduled_halves_type_ctrl_p_through_usb() {
    for (delay, fragment) in REPLIES {
        for mask in 0..4 {
            exercise(delay, fragment, mask, Side::Right, [140, 160, 840, 860], 0);
        }
    }
}

#[test]
fn scheduled_edges_survive_cable_handover() {
    for (i, tap) in SIDES.into_iter().enumerate() {
        for mask in [1 << i, 3] {
            for offset in 0..=16 {
                let attach = 192 + offset;
                let detach = 272 + offset;
                for times in [
                    [120, attach, detach, 360],
                    [120, 160, attach, 360],
                    [120, detach, 320, 360],
                    [120, attach, attach + 6, 360],
                    [120, detach, detach + 6, 360],
                ] {
                    exercise(350, 5, mask, tap, times, 0);
                }
            }
        }
    }
}

#[test]
fn stalled_usb_retains_the_short_tap_and_release_across_unplug() {
    for tap in SIDES {
        for mask in 0..4 {
            exercise(350, 5, mask, tap, [120, 275, 281, 360], 375);
        }
    }
}

fn keyboard_reports(io: &Io, now: u32, reports: &mut Vec<(u32, u8, u8)>) {
    while let Some(bytes) = io.recv(0x81) {
        let mut expected = [0; 30];
        expected[0] = 1;
        expected[1] = bytes[1];
        expected[4] = bytes[4];
        assert_eq!(bytes, expected);
        reports.push((now, bytes[1], bytes[4]));
    }
}

fn exercise(delay: u32, fragment: usize, mask: u8, tap: Side, times: [u32; 4], blocked_until: u32) {
    let [hold, press, up, release] = times;
    session(
        delay,
        fragment,
        |_| {},
        |io, rig, poll| {
            if blocked_until > 0 {
                io.limit_in(0x81, 0);
            }
            let mut reports = Vec::new();
            for now in START_MS..release + 40 {
                let wired = if (200..800).contains(&now) && (now - 200) % 200 < 80 {
                    mask
                } else {
                    0
                };
                let rows = core::array::from_fn(|i| {
                    let down = if SIDES[i] == tap {
                        press..up
                    } else {
                        hold..release
                    };
                    if down.contains(&now) { DOWN[i] } else { [0; 5] }
                });
                rig.tick(now, wired, rows);
                if now == blocked_until {
                    io.limit_in(0x81, 4);
                }
                poll();
                keyboard_reports(io, now, &mut reports);
                if (200..800).contains(&now) && (now - 200) % 100 == 75 {
                    rig.connected(wired);
                }
            }
            rig.connected(0);
            for hand in &rig.hands {
                assert_eq!(hand.driver.half.pipe(), Pipe::Up);
                assert_eq!(hand.driver.half.lights().layer(), Some(0));
                if mask == 0 {
                    assert_eq!(hand.driver.matrix.0.regs.bus.as_ref().unwrap().syncs, 0);
                }
            }
            let held = if tap == Side::Left { (0, 8) } else { (1, 0) };
            let expected = [held, (1, 8), held, (0, 0)];
            assert_eq!(
                reports.len(),
                expected.len(),
                "mask {mask}, delay {delay}, {tap:?}, {times:?}, {reports:?}"
            );
            for ((&(at, mods, keys), state), start) in reports.iter().zip(expected).zip(times) {
                assert_eq!((mods, keys), state, "{times:?}, {reports:?}");
                assert!(
                    ((start + 4).max(blocked_until)..(start + 20).max(blocked_until + 1))
                        .contains(&at),
                    "mask {mask}, {times:?}, {reports:?}"
                );
            }
        },
    );
}
