use defy_half::{
    Half, Spi,
    matrix::{Matrix, Pins},
};
use dygma_protocol::{Error, Side};
use dygma_split_link::{controller::SplitController, wired::Port};
use keyboard_engine::{
    delivery::Display,
    geometry::KEYS,
    keyboard::{Keyboard, Output},
    layout::{Action, Layer},
};
use std::cell::Cell;

struct Switches<'a> {
    right: bool,
    rows: &'a Cell<[u8; 5]>,
    inputs: u32,
    outputs: u32,
    active: Option<usize>,
    settled: bool,
}

impl Pins for Switches<'_> {
    fn input_pull_up(&mut self, gpio: u8) {
        self.inputs |= 1 << gpio;
    }

    fn output_high(&mut self, gpio: u8) {
        self.outputs |= 1 << gpio;
    }

    fn set(&mut self, gpio: u8, high: bool) {
        assert!(self.settled);
        let row = (gpio - 8) as usize;
        if high {
            assert_eq!(self.active.take(), Some(row));
        } else {
            assert!(self.active.replace(row).is_none());
        }
        self.settled = false;
    }

    fn delay_us(&mut self, us: u32) {
        assert_eq!(us, 2);
        self.settled = true;
    }

    fn levels(&self) -> u32 {
        assert!(self.settled);
        assert_eq!(self.inputs, 0x020000ff);
        assert_eq!(self.outputs, 0x1f00);
        let keys = self.active.map_or(0, |row| self.rows.get()[row]);
        ((self.right as u32) << 25) | 0x1f00 | u32::from(!keys)
    }
}

fn board(right: bool, rows: &Cell<[u8; 5]>) -> (Matrix<Switches<'_>>, Side) {
    Matrix::initialise(Switches {
        right,
        rows,
        inputs: 0,
        outputs: 0,
        active: None,
        settled: false,
    })
}

#[test]
fn every_switch_maps_directly_to_its_wire_bit_on_either_half() {
    for right in [false, true] {
        let rows = Cell::new([0; 5]);
        let (mut matrix, side) = board(right, &rows);
        assert_eq!(side, if right { Side::Right } else { Side::Left });
        for bit in 0..40 {
            let mut keys = [0; 5];
            keys[bit / 8] = 1 << (bit % 8);
            rows.set(keys);
            assert_eq!(matrix.sample(), keys);
        }
        for keys in [[255; 5], [0x55, 0xaa, 1, 64, 7], [0; 5]] {
            rows.set(keys);
            assert_eq!(matrix.sample(), keys);
        }
    }
}

#[derive(Default)]
struct Neuron<const WIRED_ONLY: bool = false> {
    controller: SplitController<WIRED_ONLY>,
    keyboard: Keyboard,
    display: Display,
    transfers: usize,
    corrupt: bool,
    sleep: Vec<(u32, bool)>,
}

fn power(display: &mut Display, sleep: &mut Vec<(u32, bool)>, now: u32, event: Output) {
    match event {
        Output::LightingEnabled(value) => display.set_enabled(value),
        Output::Sleep(value) => {
            sleep.push((now, value));
            display.set_sleep(value);
        }
        _ => {}
    }
}

struct Socket<'a, const WIRED_ONLY: bool = false>(&'a mut Neuron<WIRED_ONLY>, Port, u32);

impl<const WIRED_ONLY: bool> Spi for Socket<'_, WIRED_ONLY> {
    fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
        self.transfer(bytes, bytes.len())
    }
}

impl<const WIRED_ONLY: bool> Socket<'_, WIRED_ONLY> {
    fn transfer(&mut self, bytes: &mut [u8], count: usize) -> Result<(), Error> {
        let Self(n, port, now) = self;
        n.transfers += 1;
        let response = n.controller.response(*port);
        assert!(response.len() <= bytes.len());
        let mut reply = [255; 34];
        reply[..response.len()].copy_from_slice(response);
        if response.len() == 34 && n.corrupt {
            n.corrupt = false;
            reply[5] ^= 1;
        }
        n.controller
            .finish_lit(*port, *now, &bytes[..count], &mut n.display)?;
        while let Some(result) = n.controller.dispatch_next(*port) {
            result?;
            n.keyboard.tick(*now);
            n.keyboard.scan_rows(
                n.controller.matrix().rows(),
                || {},
                |out| power(&mut n.display, &mut n.sleep, *now, out),
            );
            n.display.set_layer(n.keyboard.top_layer());
        }
        bytes.copy_from_slice(&reply[..bytes.len()]);
        Ok(())
    }
}

fn neuron() -> Neuron {
    configured_neuron()
}

fn configured_neuron<const WIRED_ONLY: bool>() -> Neuron<WIRED_ONLY> {
    let mut n = Neuron::default();
    n.controller.set_host_connected(true);
    n.controller.set_both_wired(true);
    let mut keys = [0; KEYS];
    keys[0] = Action::MomentaryLayer(Layer::Numpad).code();
    keys[15] = keys[0];
    n.keyboard.configure_keymap(&keys);
    n.display.state.palette[4..16].copy_from_slice(&[255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 255, 255]);
    n.display.state.colors.write(0, &[1; 178]).unwrap();
    n.display.state.colors.write(178, &[2; 178]).unwrap();
    n.display.state.colors.write(178 + 35 + 34, &[3]).unwrap();
    n.display.state.colors.write(178 + 122, &[3]).unwrap();
    n.display.state.brightness = [255, 127];
    n
}

#[test]
fn momentary_press_and_release_reach_the_idle_half_on_its_next_scan() {
    check_layer_changes::<false>();
    check_layer_changes::<true>();
}

fn check_layer_changes<const WIRED_ONLY: bool>() {
    for ports in [[Port::One, Port::Two], [Port::Two, Port::One]] {
        for active in [0, 1] {
            let mut n = configured_neuron::<WIRED_ONLY>();
            let switches = [Cell::new([0; 5]), Cell::new([0; 5])];
            let (left, l) = board(false, &switches[0]);
            let (right, r) = board(true, &switches[1]);
            let mut matrices = [left, right];
            let mut halves = [Half::new(l), Half::new(r)];
            for now in 0..85 {
                n.transfers = 0;
                for i in [1 - active, active] {
                    let held = i == active && (50..70).contains(&now);
                    switches[i].set([held as u8, 0, 0, 0, 0]);
                    halves[i]
                        .scan(
                            &mut Socket(&mut n, ports[i], now),
                            now,
                            matrices[i].sample(),
                        )
                        .unwrap();
                }
                if now >= 45 {
                    assert!(n.transfers <= 12);
                    let held = (54..74).contains(&now);
                    assert_eq!(n.keyboard.top_layer(), held as u8);
                    for (i, h) in halves.iter().enumerate() {
                        assert!(h.online());
                        let on = if i == active {
                            held
                        } else {
                            (55..75).contains(&now)
                        };
                        assert_eq!(h.lights().layer(), Some(on as u8), "scan {now} side {i}");
                        assert_eq!(
                            h.lights().rgbw(0),
                            if on { [0, 255, 0, 0] } else { [255, 0, 0, 0] }
                        );
                        if on {
                            assert_eq!(
                                h.lights().rgbw(34),
                                if i == 1 {
                                    [0, 0, 255, 255]
                                } else {
                                    [0, 255, 0, 0]
                                }
                            );
                            assert_eq!(
                                h.lights().rgbw(87),
                                if i == 0 {
                                    [0, 0, 127, 127]
                                } else {
                                    [0, 127, 0, 0]
                                }
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn damaged_layer_packet_forces_a_new_handshake_and_repaint() {
    let mut n = neuron();
    let mut left = Half::new(Side::Left);
    for now in 0..85 {
        if now == 45 {
            n.corrupt = true;
            n.display.set_layer(1);
        }
        let result = left.scan(&mut Socket(&mut n, Port::Two, now), now, [0; 5]);
        if now == 45 {
            assert_eq!(result, Err(Error::InvalidCrc));
            assert!(!left.online());
            assert_eq!(left.lights().rgbw(0), [255, 0, 0, 0]);
            assert_eq!(left.lights().rgbw(35), [127, 0, 0, 0]);
        } else {
            result.unwrap();
        }
    }
    assert!(left.online());
    assert_eq!(left.lights().rgbw(0), [255, 0, 0, 0]);
}

#[test]
fn missed_idle_polls_do_not_blank_either_half_or_invent_a_press() {
    struct Missed;
    impl Spi for Missed {
        fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
            assert_eq!(bytes.len(), 2);
            bytes.fill(255);
            Ok(())
        }
    }

    let mut n = neuron();
    let mut halves = [Half::new(Side::Left), Half::new(Side::Right)];
    n.display.state.colors.write(0, &[3; 178]).unwrap();
    for now in 0..820 {
        for (half, port) in halves.iter_mut().zip([Port::One, Port::Two]) {
            if now == 600 {
                assert!(half.scan(&mut Missed, now, [0; 5]).is_err());
                assert!(!half.online());
            } else {
                half.scan(&mut Socket(&mut n, port, now), now, [0; 5])
                    .unwrap();
            }
            if now >= 50 {
                assert_eq!(half.lights().rgbw(35), [0, 0, 127, 127]);
                assert_eq!(half.lights().rgbw(0), [0, 0, 255, 255]);
                assert_eq!(n.controller.matrix().rows(), [0; 5]);
            }
        }
    }
    assert!(halves.iter().all(Half::online));
}

#[test]
fn blank_replies_share_one_budget_and_bad_headers_fail_immediately() {
    struct Delayed {
        attempts: usize,
        final_reply: usize,
        bad: bool,
    }
    impl Spi for Delayed {
        fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
            self.attempts += 1;
            assert_eq!(bytes, [255, 255]);
            assert!(self.attempts <= self.final_reply);
            if self.bad {
                bytes[1] = 0;
            } else if self.attempts == 9 || self.attempts == self.final_reply {
                bytes.copy_from_slice(&[2, 0x80]);
            }
            Ok(())
        }
    }
    for (final_reply, bad, attempts, expected) in [
        (18, false, 18, Ok(())),
        (19, false, 18, Err(Error::UnexpectedCommand)),
        (18, true, 1, Err(Error::UnexpectedCommand)),
    ] {
        let mut n = neuron();
        let mut half = Half::new(Side::Left);
        for now in 0..100 {
            half.scan(&mut Socket(&mut n, Port::One, now), now, [0; 5])
                .unwrap();
        }
        let mut spi = Delayed {
            attempts: 0,
            final_reply,
            bad,
        };
        assert_eq!(half.scan(&mut spi, 100, [0; 5]), expected);
        assert_eq!(spi.attempts, attempts);
        assert_eq!(half.online(), expected.is_ok());
    }
}

#[test]
fn repeated_transfer_faults_cannot_keep_the_last_frame_lit_indefinitely() {
    struct Unavailable;
    impl Spi for Unavailable {
        fn exchange(&mut self, _: &mut [u8]) -> Result<(), Error> {
            Err(Error::Truncated)
        }
    }
    let mut n = neuron();
    let mut half = Half::new(Side::Right);
    let fault = u32::MAX - 90;
    for now in fault - 500..fault {
        half.scan(&mut Socket(&mut n, Port::Two, now), now, [0; 5])
            .unwrap();
    }
    assert!(half.online());
    for elapsed in 0..=330 {
        let now = fault.wrapping_add(elapsed);
        assert_eq!(
            half.scan(&mut Unavailable, now, [0; 5]),
            Err(Error::Truncated)
        );
        assert!(!half.online());
        assert_eq!(half.lights().strip_buffer(255) == [0; 53], elapsed >= 300);
        assert_eq!(half.lights().key_buffer() == [0; 198], elapsed >= 300);
    }
}

#[test]
fn held_switch_recovers_after_a_neuron_reset_across_clock_wrap() {
    let mut n = neuron();
    let mut right = Half::new(Side::Right);
    for scan in 0..110 {
        let now = (u32::MAX - 52).wrapping_add(scan);
        if scan == 50 {
            n = neuron();
        }
        let mut socket = Socket(&mut n, Port::One, now);
        let result = right.scan(&mut socket, now, [2, 0, 0, 0, 0]);
        if result.is_err() {
            assert!((50..54).contains(&scan));
        }
    }
    assert!(right.online());
    assert_eq!(n.controller.matrix().rows()[0], 1 << 14);
    assert_eq!(
        n.controller
            .telemetry()
            .right
            .version
            .and_then(keyboards::component_parts),
        Some(keyboards::VERSION_PARTS)
    );
    assert_eq!(right.lights().layer(), Some(0));
}

#[test]
fn paused_half_renews_its_session_and_resends_held_keys() {
    for pause in [24, 25, 49, 50, 51, 220] {
        let mut n = neuron();
        let mut half = Half::new(Side::Left);
        let port = Port::Two;
        for t in 0..60 {
            half.scan(&mut Socket(&mut n, port, t), t, [1; 5]).unwrap();
        }
        assert_eq!(n.controller.rearm(port).unwrap().2, 25);
        let resume = 59 + pause;
        n.controller.tick(resume);
        assert_eq!(n.controller.connected(port).is_some(), pause < 50);
        for t in resume..resume + 60 {
            half.scan(&mut Socket(&mut n, port, t), t, [1; 5]).unwrap();
            if t == resume {
                assert_eq!(half.online(), pause < 25);
            }
        }
        assert!(half.online());
        assert_eq!(n.controller.matrix().rows(), [1; 5]);
        assert_eq!(half.lights().layer(), Some(1));
    }
}

#[path = "wired/interrupt.rs"]
mod interrupt;
#[path = "wired/pairing.rs"]
mod pairing;

#[test]
fn wired_effects_and_idle_recover_across_wrap() {
    for (side, port) in [(Side::Left, Port::Two), (Side::Right, Port::One)] {
        let mut n = neuron();
        let mut h = Half::new(side);
        let mut wave = None;
        for t in 0..780 {
            let now = (u32::MAX - 200).wrapping_add(t);
            match t {
                50 => n.display.set_mode(1, Default::default()),
                90 => n.display.set_mode(2, Default::default()),
                130 => n.display.set_mode(3, Default::default()),
                420..=460 if t % 10 == 0 => {
                    n.display.set_mode((t / 10 - 38) as u8, Default::default())
                }
                470 => n.display.set_mode(4, Default::default()),
                480 => n.display.set_enabled(false),
                490 => n.display.set_enabled(true),
                500 => n.display.set_mode(0, Default::default()),
                _ => {}
            }
            let mut rows = [0; 5];
            if (140..150).contains(&t) {
                rows[4] = 128;
            }
            if (520..760).contains(&t) {
                rows[0] = 1;
            }
            h.scan(&mut Socket(&mut n, port, now), now, rows).unwrap();
            let lights = h.lights();
            match t {
                60 => {
                    assert_ne!(lights.rgbw(0), lights.rgbw(1));
                    wave = Some(lights.rgbw(0));
                }
                85 => assert_ne!(Some(lights.rgbw(0)), wave),
                110 => assert_eq!(lights.rgbw(0), lights.rgbw(34)),
                148 => {
                    assert_eq!(lights.rgbw(34), [100, 0, 0, 100]);
                    assert_eq!(lights.rgbw(0), [0; 4]);
                }
                260 => assert!((1..100).contains(&lights.rgbw(34)[0])),
                419 | 465 | 485 => assert_eq!(lights.key_buffer(), [0; 198]),
                425 | 475 | 495 | 510 => assert_eq!(lights.rgbw(0), [255, 0, 0, 0]),
                435 => assert_eq!(lights.rgbw(0), [0, 255, 0, 0]),
                445 => assert_eq!(lights.rgbw(0), [0, 0, 255, 0]),
                455 => assert_eq!(lights.rgbw(0), [0, 0, 0, 255]),
                526 | 625 | 750 => {
                    assert_eq!(lights.layer(), Some(1));
                    assert_eq!(lights.rgbw(0), [0, 255, 0, 0]);
                }
                775 => {
                    assert_eq!(lights.layer(), Some(0));
                    assert_eq!(lights.rgbw(0), [255, 0, 0, 0]);
                }
                _ => {}
            }
        }
    }
}

#[test]
fn firmware_status_overrides_wire_status_and_restores_the_latest_effect() {
    use defy_half::{Battery, Status};
    for (side, port) in [(Side::Left, Port::Two), (Side::Right, Port::One)] {
        let mut n = neuron();
        let mut h = Half::new(side);
        for now in 0..130 {
            match now {
                50 => n.display.set_mode(9, Default::default()),
                60 => h.set_battery(Some(Battery::Level(41))),
                70 => n.display.set_mode(10, Default::default()),
                80 => h.set_status(Some(Status::Battery)),
                90 => n.display.set_mode(6, Default::default()),
                100 => h.set_status(None),
                110 => h.set_status(Some(Status::Battery)),
                120 => h.set_status(None),
                _ => {}
            }
            h.scan(&mut Socket(&mut n, port, now), now, [0; 5]).unwrap();
            let l = h.lights();
            match now {
                55 => assert_eq!(l.key_buffer(), [0; 198]),
                65 | 85 | 95 | 115 => {
                    assert_eq!(l.rgbw(6), [0; 4]);
                    assert_eq!(l.rgbw(13), [0, 255, 0, 0]);
                    assert_eq!(l.rgbw(20), [0, 255, 0, 0]);
                }
                75 => {
                    assert_eq!(
                        l.rgbw(if side == Side::Left { 0 } else { 6 }),
                        [150, 150, 0, 0]
                    );
                    assert_eq!(l.rgbw(1), [0, 0, 255, 0]);
                }
                105 | 125 => assert_eq!(l.rgbw(34), [0, 0, 255, 0]),
                _ => {}
            }
        }
    }
}

#[test]
fn saving_only_blanks_the_strip_on_a_low_reading_and_sleep_keeps_the_wake_key() {
    use defy_half::Battery;
    for (side, port) in [(Side::Left, Port::Two), (Side::Right, Port::One)] {
        let mut n = neuron();
        let mut half = Half::new(side);
        n.controller.set_battery_saving(1);
        n.keyboard.idle.configure(0, 1, Some(1));
        for now in 0..2180 {
            n.controller.tick(now);
            n.keyboard.tick_idle(now, now < 80, |out| {
                power(&mut n.display, &mut n.sleep, now, out)
            });
            match now {
                50 => half.set_battery(Some(Battery::Level(21))),
                55 => half.set_battery(Some(Battery::Level(20))),
                60 => n.controller.set_battery_saving(0),
                65 => n.controller.set_battery_saving(1),
                70 => half.set_battery(Some(Battery::Charging)),
                75 => half.set_battery(None),
                80 => n.controller.set_both_wired(false),
                _ => {}
            }
            let mut keys = [0; 5];
            if (2120..2145).contains(&now) {
                keys[0] = 1;
            }
            half.scan(&mut Socket(&mut n, port, now), now, keys)
                .unwrap();
            let lights = half.lights();
            match now {
                54 | 64 | 74 | 79 => assert_ne!(lights.rgbw(35), [0; 4]),
                59 | 69 => {
                    assert_eq!(lights.strip_buffer(255), [0; 53]);
                    assert_ne!(lights.rgbw(0), [0; 4]);
                }
                1090 | 2119 | 2123 => {
                    assert_eq!(lights.key_buffer(), [0; 198]);
                    assert_eq!(lights.strip_buffer(255), [0; 53]);
                }
                2130 => {
                    assert_eq!(n.keyboard.top_layer(), 1, "wake on {side:?}");
                    assert_ne!(lights.rgbw(0), [0; 4]);
                }
                2179 => assert_eq!(n.keyboard.top_layer(), 0),
                _ => {}
            }
        }
        assert_eq!(n.sleep, [(2082, true), (2124, false)]);
    }
}

#[test]
fn reconnect_reapplies_energy_saving_to_the_local_battery_sample() {
    let mut n = neuron();
    n.controller.set_battery_saving(1);
    let mut half = Half::new(Side::Left);
    half.set_battery(Some(defy_half::Battery::Level(18)));
    for now in (0..60).chain(300..360) {
        n.controller.tick(now);
        half.scan(&mut Socket(&mut n, Port::One, now), now, [0; 5])
            .unwrap();
        if now == 59 || now == 359 {
            assert!(half.online());
            assert_ne!(half.lights().rgbw(0), [0; 4]);
            assert_eq!(half.lights().strip_buffer(255), [0; 53]);
        }
    }
}

#[test]
fn both_battery_monitors_reach_the_neuron_without_delaying_keys() {
    use defy_half::coprocessor::Frame;
    let mut n = neuron();
    let mut halves = [Half::new(Side::Left), Half::new(Side::Right)];
    let mut requests = [0; 2];
    for now in 0..5100 {
        for (i, half) in halves.iter_mut().enumerate() {
            if let Some(query) = half.battery_request(now) {
                assert_eq!(query.command, [0x25, 0x22, 0x21][requests[i] % 3]);
                assert!(query.payload.is_empty());
                requests[i] += 1;
                half.battery_event(Frame {
                    command: query.command | 0x8000,
                    payload: match query.command {
                        0x25 => &[2],
                        0x22 => &[0],
                        0x21 => &[0x3b, 0x10],
                        _ => unreachable!(),
                    },
                })
                .unwrap();
            }
            let down = i == 0 && (1996..2010).contains(&now);
            half.scan(
                &mut Socket(&mut n, [Port::One, Port::Two][i], now),
                now,
                [down as u8, 0, 0, 0, 0],
            )
            .unwrap();
        }
        if (2000..2014).contains(&now) {
            assert_ne!(n.controller.matrix().rows()[0], 0);
        }
    }
    assert_eq!(requests, [18; 2]);
    let telemetry = n.controller.telemetry();
    for info in [telemetry.left, telemetry.right] {
        assert_eq!(
            info.version.and_then(keyboards::component_parts),
            Some(keyboards::VERSION_PARTS)
        );
        assert_eq!(info.level, Some(100));
        assert_eq!(info.status, Some(0));
    }
}

#[path = "../../tests/radio_startup.rs"]
mod radio_startup;

#[test]
fn cable_pairing_survives_unplug_and_opens_the_physical_pipe_on_either_socket() {
    struct Unplugged;
    impl Spi for Unplugged {
        fn exchange(&mut self, _: &mut [u8]) -> Result<(), Error> {
            Err(Error::Truncated)
        }
    }

    let address = radio_startup::address();
    assert!(dygma_protocol::rf::Address::new(0).is_none());
    for ports in [[Port::One, Port::Two], [Port::Two, Port::One]] {
        let mut n = neuron();
        let sides = [Side::Left, Side::Right];
        let mut halves = sides.map(Half::new);
        assert!(!n.controller.request_rf_pairing(address));
        for now in 0..50 {
            for (i, half) in halves.iter_mut().enumerate() {
                half.scan(&mut Socket(&mut n, ports[i], now), now, [0; 5])
                    .unwrap();
                assert_eq!(half.rf_address(), None);
            }
        }
        assert!(n.controller.request_rf_pairing(address));
        assert!(!n.controller.request_rf_pairing(address));
        for (i, half) in halves.iter_mut().enumerate() {
            half.scan(&mut Socket(&mut n, ports[i], 50), 50, [0; 5])
                .unwrap();
            assert_eq!(half.rf_address(), Some(address));
            assert!(half.start_radio(50, 0, 200).is_none());
        }
        for (i, half) in halves.iter_mut().enumerate() {
            assert_eq!(half.scan(&mut Unplugged, 51, [0; 5]), Err(Error::Truncated));
            assert!(!half.online());
            let mut radio = radio_startup::open(half, sides[i]);
            assert!(!radio.transmit(|_| panic!()).unwrap());
            radio
                .receive(defy_half::coprocessor::Frame {
                    command: 0x4012,
                    payload: &[1 + i as u8],
                })
                .unwrap();
            assert_eq!(radio.pipe(), defy_half::radio::Pipe::Up);
        }
    }
}

#[test]
fn lost_cable_cancels_undelivered_pairing_before_a_new_handshake() {
    let mut n = neuron();
    let mut halves = [radio_startup::paired(Side::Left), Half::new(Side::Right)];
    let run = |n: &mut Neuron, halves: &mut [Half; 2], start| {
        for now in start..start + 50 {
            for (port, half) in [Port::One, Port::Two].into_iter().zip(halves.iter_mut()) {
                half.scan(&mut Socket(n, port, now), now, [0; 5]).unwrap();
            }
        }
    };
    run(&mut n, &mut halves, 0);
    let address = dygma_protocol::rf::Address::new(0x98765432).unwrap();
    assert!(n.controller.request_rf_pairing(address));
    n.controller.tick(2000);
    run(&mut n, &mut halves, 2001);
    assert!(halves.iter().all(Half::online));
    assert_eq!(halves[0].rf_address(), Some(radio_startup::address()));
    assert_eq!(halves[1].rf_address(), None);
    assert!(n.controller.request_rf_pairing(address));
    run(&mut n, &mut halves, 2051);
    assert!(halves.iter().all(|h| h.rf_address() == Some(address)));
}

#[test]
fn losing_samples_clears_only_the_stale_reading_then_recovers() {
    use defy_half::coprocessor::Frame;
    for missing in [0x21, 0x22] {
        let mut n = neuron();
        let mut halves = [Half::new(Side::Left), Half::new(Side::Right)];
        for now in 0..13_100 {
            for (i, half) in halves.iter_mut().enumerate() {
                if let Some(query) = half.battery_request(now)
                    && !(i == 0 && query.command == missing && (5000..9000).contains(&now))
                {
                    half.battery_event(Frame {
                        command: 0x8000 | query.command,
                        payload: match query.command {
                            0x25 => &[2],
                            0x22 => &[0],
                            0x21 => &[0x3b, 0x10],
                            _ => unreachable!(),
                        },
                    })
                    .unwrap();
                }
                half.scan(
                    &mut Socket(&mut n, [Port::One, Port::Two][i], now),
                    now,
                    [0; 5],
                )
                .unwrap();
            }
            if matches!(now, 4500 | 8500 | 13099) {
                let t = n.controller.telemetry();
                assert!(t.left.connected && t.right.connected);
                assert_eq!((t.right.level, t.right.status), (Some(100), Some(0)));
                assert_eq!(
                    t.left.level,
                    (now != 8500 || missing != 0x21).then_some(100)
                );
                assert_eq!(t.left.status, (now != 8500 || missing != 0x22).then_some(0));
            }
        }
    }
}

#[test]
fn provider_change_clears_only_the_affected_level_until_a_valid_sample() {
    use defy_half::coprocessor::Frame;
    let mut n = neuron();
    let mut halves = [Half::new(Side::Left), Half::new(Side::Right)];
    for now in 0..900 {
        for (i, half) in halves.iter_mut().enumerate() {
            let events: &[(u16, &[u8])] = match (i, now) {
                (_, 100 | 150 | 200 | 250) => &[(0x4022, &[0])],
                (_, 300) => &[
                    (0x4025, &[2]),
                    (0x4022, &[0]),
                    (0x4021, &3800u16.to_le_bytes()),
                ],
                (1, 500) => &[(0x4025, &[3]), (0x4021, &[0, 0])],
                (1, 700) => &[(0x4021, &3900u16.to_le_bytes())],
                _ => &[],
            };
            for &(command, payload) in events {
                half.battery_event(Frame { command, payload }).unwrap();
            }
            half.scan(
                &mut Socket(&mut n, [Port::One, Port::Two][i], now),
                now,
                [0; 5],
            )
            .unwrap();
        }
        if matches!(now, 400 | 600 | 800) {
            let t = n.controller.telemetry();
            assert!(t.left.connected && t.right.connected);
            assert_eq!((t.left.level, t.left.status), (Some(40), Some(0)));
            assert_eq!(t.right.status, Some(0));
            assert_eq!(
                t.right.level,
                match now {
                    400 => Some(40),
                    600 => None,
                    _ => Some(64),
                }
            );
        }
    }
}

#[test]
fn delayed_voltage_reply_stays_unavailable_until_the_next_query() {
    use defy_half::coprocessor::Frame;
    let mut n = neuron();
    let mut half = Half::new(Side::Right);
    for now in 0..2300 {
        if let Some(query) = half.battery_request(now) {
            if query.command == 0x21 && (1000..2000).contains(&now) {
                half.battery_event(Frame {
                    command: 0x4025,
                    payload: &[2],
                })
                .unwrap();
            }
            let mv: u16 = if now >= 2000 { 3800 } else { 3900 };
            let voltage = mv.to_le_bytes();
            half.battery_event(Frame {
                command: query.command | 0x8000,
                payload: match query.command {
                    0x25 => &[1],
                    0x22 => &[0],
                    0x21 => &voltage,
                    _ => unreachable!(),
                },
            })
            .unwrap();
        }
        half.scan(&mut Socket(&mut n, Port::Two, now), now, [0; 5])
            .unwrap();
        let expected = match now {
            900 => Some(64),
            1900 => None,
            2200 => Some(40),
            _ => continue,
        };
        let right = n.controller.telemetry().right;
        assert!(right.connected);
        assert_eq!(right.level, expected);
        assert_eq!(
            right.millivolts,
            match now {
                900 => 3900,
                2200 => 3800,
                _ => 0,
            }
        );
    }
}

#[test]
fn voltage_request_survives_cable_takeover_but_not_radio_restart() {
    use defy_half::coprocessor::Frame;
    for side in [Side::Left, Side::Right] {
        for restart in [None, Some(0), Some(100)] {
            let mut n = neuron();
            let mut half = radio_startup::paired(side);
            let mut radio = radio_startup::open(&mut half, side);
            let receive = |radio: &mut defy_half::radio::Radio<'_>, command, payload: &[u8]| {
                radio.receive(Frame { command, payload })
            };
            receive(&mut radio, 0x4025, &[1]).unwrap();
            receive(&mut radio, 0x4022, &[0]).unwrap();
            assert_eq!(radio.battery_request(0).unwrap().command, 0x21);
            receive(&mut radio, 0x4021, &3900_u16.to_le_bytes()).unwrap();
            for now in 0..300 {
                if restart == Some(now) {
                    receive(&mut radio, 0x4001, &[]).unwrap();
                }
                if now == 110 {
                    let late = receive(&mut radio, 0x8021, &3900_u16.to_le_bytes());
                    let expected = restart.map_or(Ok(()), |_| Err(Error::UnexpectedCommand));
                    assert_eq!(late, expected);
                }
                if now == 200 && restart.is_some() {
                    assert_eq!(radio.battery_request(now).unwrap().command, 0x25);
                    receive(&mut radio, 0x8025, &[2]).unwrap();
                    receive(&mut radio, 0x4021, &3800_u16.to_le_bytes()).unwrap();
                }
                radio
                    .cable()
                    .scan(&mut Socket(&mut n, Port::One, now), now, [0; 5])
                    .unwrap();
                if !matches!(now, 90 | 180 | 280) {
                    continue;
                }
                let expected = match restart {
                    Some(at) if now >= at => (now >= 200).then_some(40),
                    _ => Some(64),
                };
                let t = n.controller.telemetry();
                let info = if side == Side::Left { t.left } else { t.right };
                assert!(info.connected);
                assert_eq!(
                    info.level, expected,
                    "{side:?} restart {restart:?} at {now}"
                );
            }
        }
    }
}

#[test]
fn delayed_status_reply_cannot_report_full_after_discharge_begins() {
    use defy_half::coprocessor::Frame;
    let mut n = neuron();
    let mut halves = [Half::new(Side::Left), Half::new(Side::Right)];
    for now in 0..500 {
        for (i, half) in halves.iter_mut().enumerate() {
            if now == 250 {
                half.battery_event(Frame {
                    command: 0x4025,
                    payload: &[2],
                })
                .unwrap();
                assert_eq!(half.battery_request(now).unwrap().command, 0x22);
                half.battery_event(Frame {
                    command: 0x4021,
                    payload: &3900u16.to_le_bytes(),
                })
                .unwrap();
            }
            if matches!(now, 260 | 300 | 340 | 380 | 420) {
                half.battery_event(Frame {
                    command: 0x4022,
                    payload: &[0],
                })
                .unwrap();
            }
            if now == 420 {
                half.battery_event(Frame {
                    command: 0x8022,
                    payload: &[2],
                })
                .unwrap();
            }
            half.scan(
                &mut Socket(&mut n, [Port::One, Port::Two][i], now),
                now,
                [0; 5],
            )
            .unwrap();
        }
    }
    let telemetry = n.controller.telemetry();
    for hand in [telemetry.left, telemetry.right] {
        assert_eq!((hand.level, hand.status), (Some(64), Some(0)));
    }
}

#[test]
fn wired_neuron_reconnects_both_scanners_and_observes_their_versions() {
    let mut n = configured_neuron::<true>();
    let mut halves = [Half::new(Side::Left), Half::new(Side::Right)];
    let version = Some(keyboards::component_version(keyboards::VERSION_PARTS));
    for start in [0, 100, 200] {
        n.controller.tick(start);
        assert_eq!(n.controller.matrix().rows(), [0; 5]);
        assert_eq!(n.controller.telemetry().left.version, None);
        assert_eq!(n.controller.telemetry().right.version, None);
        for now in start..start + 50 {
            for (half, port) in halves.iter_mut().zip([Port::Two, Port::One]) {
                half.scan(&mut Socket(&mut n, port, now), now, [1, 0, 0, 0, 0])
                    .unwrap();
            }
        }
        assert!(halves.iter().all(Half::online));
        assert!(halves.iter().all(|half| half.rf_address().is_none()));
        assert_eq!(n.controller.matrix().rows()[0], 0x8001);
        assert_eq!(n.controller.telemetry().left.version, version);
        assert_eq!(n.controller.telemetry().right.version, version);
    }
}

#[test]
fn stock_wired_upgrade_gets_a_fresh_top_left_key_press() {
    use dygma_protocol::{HAS_KEYS, Packet, spi::Link};

    #[derive(Default)]
    struct Stock {
        link: Link,
        key_reports: Vec<[u8; 5]>,
    }

    impl Spi for Stock {
        fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
            let mut reply = [0xff; 34];
            let response = self.link.response();
            reply[..response.len()].copy_from_slice(response);
            self.link.transfer(bytes);
            bytes.copy_from_slice(&reply[..bytes.len()]);
            while let Some(slot) = self.link.pop() {
                let packet = Packet::from_spi_slot(&slot)?;
                assert_eq!(packet.device, 1);
                match packet.command {
                    command @ (1 | 2) => {
                        let response = Packet {
                            device: 7,
                            command,
                            payload: &[],
                            more: false,
                        };
                        self.link.queue(response.to_spi_slot()?).unwrap();
                    }
                    HAS_KEYS => self.key_reports.push(packet.payload.try_into().unwrap()),
                    6 => {}
                    command => panic!("unexpected command {command}"),
                }
            }
            Ok(())
        }
    }

    let mut stock = Stock::default();
    let mut half = Half::new(Side::Left);
    let rows = Cell::new([0; 5]);
    let (mut matrix, _) = board(false, &rows);
    for now in 0..80 {
        rows.set([u8::from((40..60).contains(&now)), 0, 0, 0, 0]);
        half.scan(&mut stock, now, matrix.sample()).unwrap();
    }
    assert_eq!(stock.key_reports, [[0; 5], [1, 0, 0, 0, 0], [0; 5]]);
}
