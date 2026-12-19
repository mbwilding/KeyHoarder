use dygma_neuron_wireless::bridge::Bridge;
use dygma_protocol::{HAS_KEYS, Packet, SLOT_SIZE, spi::MAX_TRANSFER};
use dygma_split_link::wired::Port;

pub(super) fn frame(device: u8, command: u8, payload: &[u8], count: usize) -> [u8; MAX_TRANSFER] {
    let mut data = [0; MAX_TRANSFER];
    data[..2].copy_from_slice(&[(2 + count * SLOT_SIZE) as u8, 3]);
    for i in 0..count {
        let packet = Packet {
            command,
            device,
            more: i + 1 < count,
            payload: if command == HAS_KEYS && i % 2 == 1 {
                &[0; 5]
            } else {
                payload
            },
        };
        let offset = 2 + i * SLOT_SIZE;
        data[offset..offset + SLOT_SIZE].copy_from_slice(&packet.to_spi_slot().unwrap());
    }
    data
}

pub(super) fn connect(bridge: &Bridge) {
    connect_as(bridge, [1, 2]);
}

pub(super) fn connect_as(bridge: &Bridge, ids: [u8; 2]) {
    bridge.tick(0, [true; 2]);
    for (port, id) in [Port::One, Port::Two].into_iter().zip(ids) {
        for cmd in [1, 2] {
            bridge.transfer(port, 0, &[2, 1]).unwrap();
            bridge
                .transfer(port, 0, &frame(id, cmd, &[], 1)[..34])
                .unwrap();
            bridge.transfer(port, 0, &[2, 2]).unwrap();
            bridge.transfer(port, 0, &[0xff; 34]).unwrap();
        }
        assert!(bridge.connected(port).is_some());
    }
    for port in [Port::One, Port::Two] {
        for _ in 0..2 {
            bridge.transfer(port, 0, &[2, 2]).unwrap();
            bridge.transfer(port, 0, &[0xff; 34]).unwrap();
        }
    }
}
