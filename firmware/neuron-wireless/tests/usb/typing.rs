use defy_core::{controller::Controller, wired::Port};
use defy_protocol::{HAS_KEYS, Packet, Side};

const HID_IN: u8 = 0x83;
const LEFT: Port = Port::Two;
const RIGHT: Port = Port::One;

fn send(controller: &mut Controller, port: Port, ms: u32, command: u8, payload: &[u8]) {
    let packet = Packet {
        command,
        device: if port == LEFT { 1 } else { 2 },
        more: false,
        payload,
    };
    let mut frame = [0; 34];
    frame[..2].copy_from_slice(&[34, 3]);
    frame[2..].copy_from_slice(&packet.to_spi_slot().unwrap());
    controller.transfer(port, ms, &[2, 1]).unwrap();
    controller.transfer(port, ms, &frame).unwrap();
}

fn read(controller: &mut Controller, port: Port, command: u8) {
    controller.transfer(port, 0, &[2, 2]).unwrap();
    assert_eq!(&controller.response(port)[..3], &[34, 3, command]);
    controller.transfer(port, 0, &[0; 34]).unwrap();
}

fn connect(controller: &mut Controller, port: Port) {
    send(controller, port, 0, 1, &[]);
    read(controller, port, 1);
    send(controller, port, 0, 2, &[]);
    for command in [2, 51, 52] {
        read(controller, port, command);
    }
}

#[test]
fn disconnect_during_ctrl_p_releases_only_the_missing_half_on_usb() {
    super::session(|io, events, poll| {
        let mut controller = Controller::default();
        controller.set_host_connected(true);
        controller.set_both_wired(true);
        connect(&mut controller, LEFT);
        connect(&mut controller, RIGHT);
        read(&mut controller, LEFT, 51);
        read(&mut controller, LEFT, 52);
        let mut check = |controller: &Controller, modifier, key_bits| {
            events.scan(controller.matrix());
            poll();
            let mut expected = [0; 30];
            expected[0] = 1;
            expected[1] = modifier;
            expected[4] = key_bits;
            assert_eq!(io.recv(HID_IN).unwrap(), expected);
            assert_eq!(io.recv(HID_IN), None);
        };

        send(&mut controller, LEFT, 1, HAS_KEYS, &[0, 0, 0, 0, 1]);
        check(&controller, 1, 0);
        send(&mut controller, RIGHT, 101, HAS_KEYS, &[0, 4, 0, 0, 0]);
        check(&controller, 1, 8);

        controller.tick(1001);
        assert_eq!(controller.connected(LEFT), None);
        assert_eq!(controller.connected(RIGHT), Some(Side::Right));
        check(&controller, 0, 8);
        send(&mut controller, RIGHT, 1002, HAS_KEYS, &[0; 5]);
        check(&controller, 0, 0);
    });
}
