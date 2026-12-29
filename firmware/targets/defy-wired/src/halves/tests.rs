use super::*;
use dygma_protocol::{Packet, SLOT_SIZE, Side};

fn receive(c: &mut WiredNeuron, events: &Events, port: Port, now: u32, rx: &[u8]) {
    c.finish_lit(port, now, rx, &mut events.display.borrow_mut())
        .unwrap();
    dispatch(c, events, port);
}

fn send(c: &mut WiredNeuron, events: &Events, port: Port, device: u8, command: u8, payload: &[u8]) {
    receive(c, events, port, 0, &[2, 1]);
    assert_eq!(c.response(port), [2, 0x80]);
    let mut frame = [0; 34];
    frame[..2].copy_from_slice(&[34, 3]);
    frame[2..].copy_from_slice(
        &Packet {
            command,
            device,
            more: false,
            payload,
        }
        .to_spi_slot()
        .unwrap(),
    );
    receive(c, events, port, 0, &frame);
    assert_eq!(c.response(port), [2, 0x80]);
}

fn read(c: &mut WiredNeuron, events: &Events, port: Port) -> [u8; SLOT_SIZE] {
    receive(c, events, port, 0, &[0xff; 2]);
    assert_eq!(c.response(port), [2, 0x85]);
    receive(c, events, port, 0, &[2, 2]);
    assert_eq!(c.response(port)[..2], [34, 3]);
    let slot = c.response(port)[2..].try_into().unwrap();
    assert_eq!(Packet::from_spi_slot(&slot).unwrap().device, 7);
    receive(c, events, port, 0, &[0xff; 34]);
    slot
}

fn connect(c: &mut WiredNeuron, events: &Events, port: Port, device: u8) {
    send(c, events, port, device, 1, &[]);
    assert_eq!(read(c, events, port)[0], 1);
    send(c, events, port, device, 2, &[]);
    assert_eq!(read(c, events, port)[0], 2);
    let slot = read(c, events, port);
    let status = Packet::from_spi_slot(&slot).unwrap();
    assert_eq!(status.command, 52);
    assert_eq!(status.payload, [u8::from(events.online()), 0, 1, 1]);
}

#[test]
fn both_sockets_route_by_side_and_release_only_the_missing_half() {
    for (left, right) in [(Port::One, Port::Two), (Port::Two, Port::One)] {
        let mut c = WiredNeuron::default();
        let events = Events::new();
        events.set_configured(true);
        tick(&mut c, &events, 0);
        connect(&mut c, &events, left, 1);
        connect(&mut c, &events, right, 2);
        send(&mut c, &events, left, 1, 10, &[1, 0, 0, 0, 0]);
        send(&mut c, &events, right, 2, 10, &[1, 0, 0, 0, 0]);
        assert_eq!(c.matrix().rows()[0], 0x8001);
        receive(&mut c, &events, right, 800, &[0xff; 2]);
        tick(&mut c, &events, 1000);
        assert_eq!(c.connected(left), None);
        assert_eq!(c.connected(right), Some(Side::Right));
        assert_eq!(c.matrix().rows()[0], 0x8000);
    }
}

#[test]
fn stock_halves_receive_wired_host_status_and_lighting() {
    let mut c = WiredNeuron::default();
    let events = Events::new();
    let port = Port::One;
    tick(&mut c, &events, 0);
    connect(&mut c, &events, port, 1);
    events.set_configured(true);
    tick(&mut c, &events, 0);
    let slot = read(&mut c, &events, port);
    let status = Packet::from_spi_slot(&slot).unwrap();
    assert_eq!(status.command, 52);
    assert_eq!(status.payload, [1, 0, 1, 1]);
    assert!(status.more);
    assert!(matches!(read(&mut c, &events, port)[0], 20..=29));
}

#[test]
fn wrong_side_and_corrupt_packets_cannot_inject_keys() {
    let mut c = WiredNeuron::default();
    let events = Events::new();
    let port = Port::One;
    tick(&mut c, &events, 0);
    connect(&mut c, &events, port, 1);
    send(&mut c, &events, port, 2, 10, &[1, 0, 0, 0, 0]);
    assert_eq!(c.matrix().rows()[0], 0);
    assert_eq!(c.connected(port), None);
    connect(&mut c, &events, port, 1);
    receive(&mut c, &events, port, 0, &[2, 1]);
    let mut frame = [0; 34];
    frame[..7].copy_from_slice(&[34, 3, 10, 1, 5, 0, 1]);
    receive(&mut c, &events, port, 0, &frame);
    assert_eq!(c.matrix().rows()[0], 0);
    send(&mut c, &events, port, 1, 10, &[1, 0, 0, 0, 0]);
    assert_eq!(c.matrix().rows()[0], 1);
}
