use dygma_protocol::{Error, Packet, SLOT_SIZE, Side};
use dygma_split_link::{ScanMatrix, controller::Controller, wired::Port};

const POLL: &[u8] = &[0xff; 2];
const SEND: &[u8] = &[2, 1];
const READ: &[u8] = &[2, 2];
const PROBE: &[u8] = &[1, 5, 0, 0xd6];
const ACK: &[u8] = &[2, 5, 0x80, 0x5a];
const CONFIG: &[u8] = &[51, 5, 0x81, 0xde, 0];
const STATUS: &[u8] = &[52, 5, 4, 0x18, 1, 0, 1, 0];

fn data(prefix: &[u8]) -> [u8; 34] {
    let mut frame = [0; 34];
    frame[..2].copy_from_slice(&[34, 3]);
    frame[2..2 + prefix.len()].copy_from_slice(prefix);
    frame
}

fn send(c: &mut Controller, p: Port, t: u32, prefix: &[u8]) {
    c.transfer(p, t, SEND).unwrap();
    assert_eq!(c.response(p), [2, 0x80]);
    c.transfer(p, t, &data(prefix)).unwrap();
    assert_eq!(c.response(p), [2, 0x80]);
}

fn read(c: &mut Controller, p: Port, t: u32, expected: &[u8]) {
    c.transfer(p, t, POLL).unwrap();
    assert_eq!(c.response(p), [2, 0x85]);
    c.transfer(p, t, READ).unwrap();
    assert_eq!(c.response(p), data(expected));
    c.transfer(p, t, &[0xff; 34]).unwrap();
}

fn connect(c: &mut Controller, p: Port, t: u32, side: Side) {
    let (alive, connected) = match side {
        Side::Left => ([1, 1, 0, 0x7d], [2, 1, 0, 0x47]),
        Side::Right => ([1, 2, 0, 0xc0], [2, 2, 0, 0xfa]),
    };
    send(c, p, t, &alive);
    read(c, p, t, PROBE);
    send(c, p, t, &connected);
    for reply in [ACK, CONFIG, STATUS] {
        read(c, p, t, reply);
    }
    assert_eq!(c.connected(p), Some(side));
}

fn setup() -> Controller {
    let mut c = Controller::default();
    c.set_host_connected(true);
    c.set_both_wired(true);
    c
}

fn keys(device: u8, row: u8) -> [u8; SLOT_SIZE] {
    Packet {
        command: 10,
        device,
        more: false,
        payload: &[row, 0, 0, 0, 0],
    }
    .to_spi_slot()
    .unwrap()
}

#[test]
fn stock_handshake_and_chord_on_either_socket() {
    for (left, right) in [(Port::One, Port::Two), (Port::Two, Port::One)] {
        let mut c = setup();
        connect(&mut c, left, 0, Side::Left);
        connect(&mut c, right, 1, Side::Right);
        read(&mut c, left, 2, CONFIG);
        read(&mut c, left, 2, STATUS);
        send(&mut c, left, 5, &keys(1, 1));
        send(&mut c, right, 6, &keys(2, 1));
        assert_eq!(c.matrix().rows()[0], 0x8001);
        c.transfer(right, 800, POLL).unwrap();
        c.tick(1005);
        assert_eq!(c.matrix().rows()[0], 0x8000);
        assert_eq!(c.connected(left), None);
        connect(&mut c, left, 1006, Side::Left);
        send(&mut c, left, 1007, &keys(1, 2));
        assert_eq!(c.matrix().rows()[0], 0x8002);
    }
}

#[test]
fn stock_rechecks_do_not_release_the_fast_half_or_block_a_fresh_handshake() {
    for (left, right) in [(Port::One, Port::Two), (Port::Two, Port::One)] {
        let mut c = setup();
        connect(&mut c, left, 0, Side::Left);
        send(&mut c, right, 1, &[1, 2, 0, 0xc0]);
        read(&mut c, right, 1, PROBE);
        let fast = Packet {
            command: 2,
            device: 2,
            more: false,
            payload: dygma_protocol::FAST_WIRED,
        };
        send(&mut c, right, 1, &fast.to_spi_slot().unwrap());
        for reply in [ACK, CONFIG, STATUS] {
            read(&mut c, right, 1, reply);
        }
        read(&mut c, left, 2, CONFIG);
        read(&mut c, left, 2, STATUS);
        send(&mut c, left, 3, &keys(1, 1));
        send(&mut c, right, 3, &keys(2, 1));
        assert_eq!(c.matrix().rows()[0], 0x8001);
        for t in 4..=10033 {
            c.transfer(right, t, POLL).unwrap();
            c.transfer(right, t, POLL).unwrap();
            if (t - 3) % 1003 == 0 {
                c.transfer(left, t, POLL).unwrap();
                assert_eq!(c.response(left), [2, 0x82]);
                assert_eq!(c.connected(left), None);
                assert_eq!(c.connected(right), Some(Side::Right));
                assert_eq!(c.matrix().rows()[0], 0x8000);
            }
        }
        connect(&mut c, left, 10034, Side::Left);
        send(&mut c, left, 10035, &keys(1, 4));
        assert_eq!(c.matrix().rows()[0], 0x8004);
        send(&mut c, right, 10036, &keys(2, 0));
        send(&mut c, left, 10037, &keys(1, 0));
        assert_eq!(c.matrix().rows(), [0; 5]);
    }
}

#[test]
fn corrupt_slot_does_not_hide_valid_neighbour() {
    let mut c = setup();
    let port = Port::One;
    connect(&mut c, port, 0, Side::Left);
    let mut frame = vec![66, 3];
    frame.extend(keys(1, 1));
    frame[5] ^= 1;
    frame.extend(keys(1, 2));
    c.transfer(port, 2, SEND).unwrap();
    assert_eq!(c.transfer(port, 2, &frame), Err(Error::InvalidCrc));
    assert_eq!(c.matrix().rows()[0], 2);
    c.transfer(port, 3, SEND).unwrap();
    c.transfer(port, 3, &frame[..34]).unwrap();
    assert_eq!(c.response(port), [2, 0x81]);
    assert_eq!(c.matrix().rows()[0], 2);
}

#[test]
fn timeout_cancels_prepared_response_and_partial_input() {
    let mut c = setup();
    let port = Port::Two;
    connect(&mut c, port, 0, Side::Right);
    c.set_host_connected(false);
    c.transfer(port, 10, READ).unwrap();
    assert_eq!(c.response(port)[0], 34);
    c.tick(1010);
    assert_eq!(c.response(port), [2, 0x82]);
    c.set_host_connected(true);
    connect(&mut c, port, 1011, Side::Left);
    c.transfer(port, 1012, SEND).unwrap();
    c.transfer(port, 2012, &data(&keys(1, 1))).unwrap();
    assert_eq!(c.response(port), [2, 0x81]);
    assert_eq!(c.matrix().rows(), [0; 5]);
}

#[test]
fn polls_do_not_consume_probes_and_late_acks_cancel_retries() {
    let mut c = setup();
    let p = Port::One;
    send(&mut c, p, 0, &[1, 1, 0, 0x7d]);
    for t in [1, 50, 100] {
        c.transfer(p, t, POLL).unwrap();
        assert_eq!(c.response(p), [2, 0x85]);
    }
    read(&mut c, p, 101, PROBE);
    c.transfer(p, 200, POLL).unwrap();
    assert_eq!(c.response(p), [2, 0x82]);
    c.transfer(p, 201, POLL).unwrap();
    assert_eq!(c.response(p), [2, 0x85]);
    send(&mut c, p, 202, &[2, 1, 0, 0x47]);
    read(&mut c, p, 203, ACK);
    send(&mut c, p, 204, &[1, 1, 0, 0x7d]);
    read(&mut c, p, 205, PROBE);
    send(&mut c, p, 206, &keys(1, 1));
    assert_eq!(c.matrix().rows(), [0; 5]);
}

#[test]
fn batched_press_and_release_produce_distinct_usb_reports() {
    use keyboard_engine::keyboard::{Keyboard, Output};
    let mut c = setup();
    let mut k = Keyboard::default();
    let mut reports = Vec::new();
    connect(&mut c, Port::Two, 0, Side::Left);
    let mut frame = vec![66, 3];
    frame.extend(keys(1, 1));
    frame.extend(keys(1, 0));
    c.transfer(Port::Two, 1, SEND).unwrap();
    c.transfer_each(Port::Two, 2, &frame, |matrix| {
        k.scan(matrix, |report| reports.push(report));
    })
    .unwrap();
    let mut released = [0; 30];
    released[0] = 1;
    let mut escape = released;
    escape[7] = 2;
    assert_eq!(
        reports,
        [Output::Keyboard(escape), Output::Keyboard(released)]
    );
}

#[test]
fn unplugging_the_right_half_releases_shift_but_preserves_q() {
    use keyboard_engine::keyboard::{Keyboard, Output};
    let mut c = setup();
    let mut k = Keyboard::default();
    let mut reports = Vec::new();
    connect(&mut c, Port::One, 0, Side::Right);
    connect(&mut c, Port::Two, 1, Side::Left);
    for (port, time, device, rows) in [
        (Port::One, 2, 2, [0, 0, 1, 0, 0]),
        (Port::Two, 3, 1, [0, 2, 0, 0, 0]),
    ] {
        let packet = Packet {
            command: 10,
            device,
            more: false,
            payload: &rows,
        };
        c.transfer(port, time, SEND).unwrap();
        c.transfer_each(
            port,
            time,
            &data(&packet.to_spi_slot().unwrap()),
            |matrix| {
                k.scan(matrix, |report| reports.push(report));
            },
        )
        .unwrap();
    }
    for t in [1002, 1003] {
        c.tick(t);
        k.scan(c.matrix(), |report| reports.push(report));
    }
    let mut idle = [0; 30];
    idle[0] = 1;
    let mut shift = idle;
    shift[1] = 0x20;
    let mut chord = shift;
    chord[4] = 0x10;
    let mut q = chord;
    q[1] = 0;
    assert_eq!(reports, [shift, chord, q, idle].map(Output::Keyboard));
}

#[test]
fn restarted_neuron_retries_before_an_online_half_repeats_its_probe() {
    let mut c = setup();
    let p = Port::One;
    send(&mut c, p, 0, &keys(1, 1));
    assert_eq!(c.matrix().rows(), [0; 5]);
    read(&mut c, p, 1, PROBE);
    send(&mut c, p, 2, &[1, 1, 0, 0x7d]);
    assert_eq!(c.connected(p), None);
    c.transfer(p, 2, POLL).unwrap();
    assert_eq!(c.response(p), [2, 0x82]);
    c.transfer(p, 102, POLL).unwrap();
    assert_eq!(c.response(p), [2, 0x85]);
    c.transfer(p, 202, POLL).unwrap();
    c.transfer(p, 202, READ).unwrap();
    assert_eq!(c.response(p), data(PROBE));
    c.transfer(p, 202, &[0xff; 34]).unwrap();
    send(&mut c, p, 203, &[2, 1, 0, 0x47]);
    read(&mut c, p, 204, ACK);
    assert_eq!(c.connected(p), Some(Side::Left));
}

#[test]
fn rapid_half_restart_releases_keys_without_waiting_for_link_expiry() {
    let mut c = setup();
    let p = Port::Two;
    connect(&mut c, p, 0, Side::Left);
    send(&mut c, p, 1, &keys(1, 1));
    assert_eq!(c.matrix().rows()[0], 1);
    c.transfer(p, 401, POLL).unwrap();
    send(&mut c, p, 402, &[1, 1, 0, 0x7d]);
    assert_eq!(c.matrix().rows(), [0; 5]);
    assert_eq!(c.connected(p), None);
    read(&mut c, p, 403, PROBE);
    send(&mut c, p, 404, &[2, 1, 0, 0x47]);
    read(&mut c, p, 405, ACK);
    assert_eq!(c.connected(p), Some(Side::Left));
}

#[test]
fn expired_send_grant_rejects_late_data_and_allows_a_clean_retry() {
    let mut c = setup();
    let p = Port::One;
    connect(&mut c, p, 0, Side::Left);
    c.transfer(p, 1, SEND).unwrap();
    let armed = c.response(p).to_vec();
    c.tick(1001);
    assert_eq!(armed, [2, 0x80]);
    c.transfer(p, 1002, POLL).unwrap();
    assert_eq!(c.response(p), [2, 0x82]);
    c.transfer(p, 1003, &data(&keys(1, 1))).unwrap();
    assert_eq!(c.response(p), [2, 0x81]);
    c.transfer(p, 1004, POLL).unwrap();
    assert_eq!(c.response(p), [2, 0x82]);
    assert_eq!(c.matrix().rows(), [0; 5]);
    connect(&mut c, p, 1005, Side::Left);
    send(&mut c, p, 1006, &keys(1, 1));
    assert_eq!(c.matrix().rows()[0], 1);
}

#[test]
fn reboot_between_request_and_grant_returns_the_half_to_status_processing() {
    for p in [Port::One, Port::Two] {
        let mut c = setup();
        connect(&mut c, p, 0, Side::Left);
        c.transfer(p, 1, SEND).unwrap();
        assert_eq!(c.response(p), [2, 0x80]);

        c = setup();
        for (ms, expected) in [(101, 0x82), (201, 0x82), (301, 0x82), (401, 0x84)] {
            assert_eq!(c.response(p), [2, expected]);
            c.transfer(p, ms, POLL).unwrap();
            assert_eq!(c.connected(p), None);
        }

        // Status and preflight precede the half's retry of its queued write.
        for ms in 402..=403 {
            assert_eq!(c.response(p), [2, 0x82]);
            c.transfer(p, ms, POLL).unwrap();
        }
        send(&mut c, p, 404, &keys(1, 1));
        assert_eq!(c.matrix().rows(), [0; 5]);
        read(&mut c, p, 405, PROBE);
        send(&mut c, p, 406, &[1, 1, 0, 0x7d]);
        read(&mut c, p, 505, PROBE);
        send(&mut c, p, 506, &[2, 1, 0, 0x47]);
        read(&mut c, p, 507, ACK);
        send(&mut c, p, 508, &keys(1, 1));
        assert_eq!(c.matrix().rows()[0], 1);
        send(&mut c, p, 509, &keys(1, 0));
        assert_eq!(c.matrix().rows(), [0; 5]);
    }
}

#[test]
fn battery_reports_survive_corrupt_slots_and_expire_with_their_own_socket() {
    let mut c = setup();
    let left = Port::Two;
    let right = Port::One;
    connect(&mut c, left, 0, Side::Left);
    connect(&mut c, right, 1, Side::Right);
    read(&mut c, left, 2, CONFIG);
    read(&mut c, left, 2, STATUS);
    send(&mut c, left, 3, &keys(1, 1));
    let battery = |device, level| {
        Packet {
            command: 40,
            device,
            more: false,
            payload: &[level],
        }
        .to_spi_slot()
        .unwrap()
    };
    send(&mut c, left, 4, &battery(1, 22));
    send(&mut c, right, 5, &battery(2, 89));
    let mut corrupt = data(&battery(2, 1));
    corrupt[5] ^= 1;
    c.transfer(right, 6, SEND).unwrap();
    assert_eq!(c.transfer(right, 6, &corrupt), Err(Error::InvalidCrc));
    assert_eq!(c.telemetry().left.level, Some(22));
    assert_eq!(c.telemetry().right.level, Some(89));
    assert_eq!(c.matrix().rows()[0], 1);
    c.tick(1004);
    assert_eq!(c.telemetry().left.level, None);
    assert_eq!(c.telemetry().right.level, Some(89));
    c.tick(1006);
    assert_eq!(c.telemetry(), Default::default());
}
