#![cfg(feature = "battery-trace")]

use dygma_connection::samples;
use dygma_protocol::{OwnedPacket, Packet, Side};
use dygma_split_link::{
    battery::Battery,
    diagnostics::battery::append,
    wired::{BATTERY_LEVEL, BATTERY_STATUS, Port, Wired},
};
use heapless::Deque;

#[test]
fn accepted_samples_survive_transport_changes() {
    let mut cable = Wired::default();
    let send = |cable: &mut Wired, time, command, payload: &[u8]| {
        cable.receive(
            Port::Two,
            time,
            Packet {
                device: 1,
                command,
                more: false,
                payload,
            },
        )
    };
    send(&mut cable, 1, 1, &[]).unwrap();
    cable.pop(Port::Two).unwrap();
    send(&mut cable, 2, 2, &[]).unwrap();
    send(&mut cable, 3, BATTERY_LEVEL, &[100]).unwrap();
    send(&mut cable, 4, BATTERY_LEVEL, &[1, 160, 15]).unwrap();
    send(&mut cable, 5, BATTERY_STATUS, &[2]).unwrap();
    assert!(send(&mut cable, 6, BATTERY_LEVEL, &[1, 1]).is_err());
    cable.disconnect(Port::Two);

    let mut battery = Battery::default();
    let mut queue = Deque::<_, 4>::new();
    for (command, payload) in [
        (BATTERY_LEVEL, &[65][..]),
        (BATTERY_STATUS, &[0]),
        (BATTERY_STATUS, &[1, 2]),
    ] {
        queue
            .push_back(
                OwnedPacket::try_from(Packet {
                    device: 3,
                    command,
                    more: false,
                    payload,
                })
                .unwrap(),
            )
            .ok()
            .unwrap();
    }
    assert_eq!(
        samples::drain(10, &mut queue, Side::Left, &mut battery, 4),
        (2, true)
    );
    assert_eq!(battery.readings().0, Some(65));
    assert_eq!(queue.len(), 1);
    let mut out = [0; 276];
    assert_eq!(append(&mut out, 176), 276);
    assert_eq!(&out[176..180], b"BAT1");
    assert_eq!(&out[180..192], &[2, 0, 0, 0, 4, 0, 0, 0, 3, 1, 160, 15]);
    assert_eq!(&out[192..204], &[1, 0, 0, 0, 5, 0, 0, 0, 1, 2, 0, 0]);
    assert_eq!(&out[204..216], &[1, 0, 0, 0, 10, 0, 0, 0, 1, 65, 0, 0]);
    assert_eq!(&out[216..228], &[1, 0, 0, 0, 10, 0, 0, 0, 1, 0, 0, 0]);
    assert_eq!(&out[228..], &[0; 48]);
}
