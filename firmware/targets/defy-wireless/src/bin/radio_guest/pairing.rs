use super::*;
use core::{pin::pin, task::Poll};
use dygma_neuron_wireless::{
    Events,
    ble_host::{
        pairing::{Exchange, Keypad},
        startup::Resources,
    },
    bluetooth::Endpoint,
    bridge::Bridge,
};
use dygma_protocol::{HAS_KEYS, Packet};
use dygma_split_link::wired::Port::{self, One, Two};
use embassy_futures::poll_once;

#[path = "saved.rs"]
pub(crate) mod saved;

static INDICATION: AtomicU32 = AtomicU32::new(0);
static PHASE: AtomicU32 = AtomicU32::new(0);
static PUBLIC: AtomicU32 = AtomicU32::new(0);
static SENT: AtomicU32 = AtomicU32::new(0);
static CLOCK: AtomicU32 = AtomicU32::new(0);

fn send(bridge: &Bridge, port: Port, command: u8, payload: &[u8]) {
    send_at(bridge, port, command, payload, 0);
}

fn send_at(bridge: &Bridge, port: Port, command: u8, payload: &[u8], now: u32) {
    let mut frame = [0; 34];
    frame[..2].copy_from_slice(&[34, 3]);
    frame[2..].copy_from_slice(
        &Packet {
            command,
            device: if port == One { 2 } else { 1 },
            more: false,
            payload,
        }
        .to_spi_slot()
        .unwrap(),
    );
    bridge.transfer(port, now, &[2, 1]).unwrap();
    bridge.transfer(port, now, &frame).unwrap();
}

fn connect(bridge: &Bridge, port: Port) {
    for cmd in [1, 2] {
        send(bridge, port, cmd, &[]);
        bridge.transfer(port, 0, &[2, 2]).unwrap();
        let mut response = [0; dygma_protocol::spi::MAX_TRANSFER];
        assert_eq!(bridge.response(port, &mut response), 34);
        bridge.transfer(port, 0, &[0; 34]).unwrap();
    }
    assert!(bridge.connected(port).is_some());
    send(bridge, port, HAS_KEYS, &[0; 5]);
}

fn raise() {
    cortex_m::peripheral::NVIC::pend(interrupt::EGU2_SWI2);
}

pub fn run() -> ! {
    let p = unsafe { Peripherals::steal() };
    let mut events = Events::new();
    let keypad = Keypad::temporary();
    let endpoint = Endpoint::new(&mut events);
    let bridge = Bridge::pairing(endpoint.events(), &keypad);
    bridge.tick(0, [true; 2]);
    if scenario() != 13 {
        connect(&bridge, One);
    }
    connect(&bridge, Two);
    crate::require_disabled().unwrap();
    let mut task = pin!(s140::peer::run(s140::resources!(p), endpoint, &keypad));
    if scenario() == 13 {
        assert!(poll_once(task.as_mut()).is_pending());
        assert_eq!(PHASE.load(Ordering::Relaxed), 0);
        assert_eq!(keypad.missing(), 2);
        connect(&bridge, One);
    }
    let first = poll_once(task.as_mut());
    if let Some(id) = [0x32, 0x42, 0x44].get(scenario().wrapping_sub(14) as usize) {
        assert_eq!(first, Poll::Ready(Err((Stage::RESOURCES, 8, *id))));
        assert_eq!(PHASE.load(Ordering::Relaxed), 0);
        exit(0);
    }
    if scenario() == 8 {
        assert_eq!(first, Poll::Ready(Err((Stage::SECURITY, 1, 0x13))));
        exit(0);
    }
    assert!(first.is_pending());
    assert_eq!(PHASE.load(Ordering::Relaxed), 5);
    if scenario() == 11 {
        bridge.disconnect_halves();
        bridge.tick(0, [true; 2]);
        assert!(poll_once(task.as_mut()).is_pending());
        connect(&bridge, One);
        connect(&bridge, Two);
    }
    bridge.tick(1, [true; 2]);
    let keys = if scenario() == 11 {
        [
            (One, 3, 4),
            (One, 3, 3),
            (One, 3, 2),
            (One, 1, 4),
            (One, 1, 3),
            (One, 2, 1),
        ]
    } else {
        [
            (Two, 0, 1),
            (Two, 0, 2),
            (Two, 0, 3),
            (One, 0, 6),
            (One, 0, 5),
            (One, 0, 3),
        ]
    };
    for (port, row, bit) in keys {
        let mut rows = [0; 5];
        rows[row] = 1 << bit;
        send(&bridge, port, HAS_KEYS, &rows);
        if scenario() == 12 && port == Two && bit == 1 {
            connect(&bridge, One);
        }
        assert!(poll_once(task.as_mut()).is_pending());
        send(&bridge, port, HAS_KEYS, &[0; 5]);
    }
    let next = poll_once(task.as_mut());
    if scenario() == 9 {
        assert_eq!(next, Poll::Ready(Err((Stage::SECURITY, 0x81, 0x19))));
        assert_eq!(SENT.load(Ordering::Relaxed), 0);
        exit(0);
    }
    if scenario() == 10 {
        assert_eq!(next, Poll::Ready(Err((Stage::SECURITY, 1, 0x1a))));
        assert_eq!(SENT.load(Ordering::Relaxed), 0);
        exit(0);
    }
    assert!(next.is_pending());
    bridge.tick(2, [true; 2]);
    send(&bridge, One, HAS_KEYS, &[0, 2, 0, 0, 0]);
    assert!(poll_once(task.as_mut()).is_pending());
    send(&bridge, One, HAS_KEYS, &[0; 5]);
    assert!(poll_once(task.as_mut()).is_pending());
    assert_eq!(SENT.load(Ordering::Relaxed), 3);
    if scenario() == 17 {
        for now in [10, 510, 1010] {
            for port in [One, Two] {
                send_at(&bridge, port, HAS_KEYS, &[1, 0, 0, 0, 0], now);
            }
            assert!(poll_once(task.as_mut()).is_pending());
        }
        send_at(&bridge, One, HAS_KEYS, &[0; 5], 1030);
        assert!(poll_once(task.as_mut()).is_pending());
        send_at(&bridge, Two, HAS_KEYS, &[0; 5], 1050);
        assert_eq!(
            poll_once(task.as_mut()),
            Poll::Ready(Ok(3 | dygma_device::defy::trial::typing::CORNERS))
        );
        exit(0);
    }
    PHASE.store(10, Ordering::Relaxed);
    raise();
    assert_eq!(poll_once(task.as_mut()), Poll::Ready(Ok(3)));
    exit(0)
}

fn packet(a: u32, b: u32) -> u32 {
    if saved::cancelling() {
        return 5;
    }
    let n = PHASE.load(Ordering::Relaxed);
    let mut data = [0; 48];
    data[4] = 3;
    let resumed = saved::resumed();
    let (id, len): (u8, u16) = match n {
        0 => {
            if scenario() == 31 {
                data[8..15].copy_from_slice(&saved::ADDRESS);
            } else if resumed {
                data[8..15].copy_from_slice(&saved::ADDRESS);
                data[8] |= 1;
                data[9] ^= u8::from(scenario() == 19);
            }
            data[15] = 1;
            data[24] = 2;
            (0x10, 44)
        }
        1 if resumed
            && scenario() == 18
            && INDICATION
                .compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok() =>
        {
            data[10..16].copy_from_slice(&[42, 0, 2, 0, 4, 0]);
            (0x39, 20)
        }
        1 => {
            data[6] = 247;
            (0x55, 8)
        }
        2 if resumed => {
            data[8..15].copy_from_slice(&saved::ADDRESS);
            data[9] ^= u8::from(scenario() == 20);
            data[26] = 1;
            if scenario() == 18 {
                data[8..15].copy_from_slice(&[4, 7, 8, 9, 10, 11, 0x4c]);
                data[26] = 0xf9;
            }
            (if scenario() == 27 { 0x13 } else { 0x14 }, 28)
        }
        3 if resumed => {
            data[8..10].copy_from_slice(&[if scenario() == 21 { 0x21 } else { 0x41 }, 16]);
            (0x1a, 10)
        }
        4 if resumed => return 5,
        2 => {
            data[8..13].copy_from_slice(&[if scenario() == 8 { 0x41 } else { 0x45 }, 0, 16, 0, 0]);
            if scenario() >= 18 && scenario() != 31 {
                data[11] = 2;
            }
            (0x13, 13)
        }
        3 => {
            data[8..12].copy_from_slice(&PUBLIC.load(Ordering::Relaxed).to_le_bytes());
            (0x18, 16)
        }
        4 => {
            data[8] = 1;
            (0x17, 9)
        }
        6 => {
            data[8..11].copy_from_slice(&[if scenario() == 9 { 0x81 } else { 0 }, 8, 15]);
            if scenario() >= 18 {
                data[9..14].copy_from_slice(&[12, 15, 0, 1, if scenario() == 31 { 0 } else { 2 }]);
            }
            (0x19, 14)
        }
        7 => {
            data[8..10].copy_from_slice(&[if scenario() == 10 { 0x21 } else { 0x41 }, 16]);
            (0x1a, 10)
        }
        8 => {
            data[6] = 11;
            data[12] = 1;
            data[16] = 2;
            data[18] = 1;
            (0x50, 20)
        }
        10 => (0x11, 9),
        _ => return 5,
    };
    data[0] = id;
    data[2] = len as u8;
    write(a, data);
    write(b, len);
    if id != 0x39 {
        PHASE.store(n + 1, Ordering::Relaxed);
    }
    0
}

pub fn dispatch(id: u8, [a, b, c, d]: [u32; 4]) -> u32 {
    if scenario() >= 18
        && let Some(result) = saved::dispatch(id, [a, b, c, d])
    {
        return result;
    }
    match id {
        0x32 | 0x42 | 0x44 => {
            let n = CLOCK.fetch_add(1, Ordering::Relaxed);
            assert_eq!(id, [0x32, 0x42, 0x44][n as usize]);
            assert_eq!((b, c, d), (0, 0, 0));
            if id != 0x44 {
                assert_eq!(a, 0);
            }
            if scenario() == 14 + n {
                return 8;
            }
            if id == 0x44 {
                write(a, 1u32);
            }
        }
        0x31 => {
            assert_eq!(b, 8);
            write(a, [1u8; 8]);
        }
        0xa4 => {
            assert_eq!((scenario(), a, b), (18, 3, 42));
            assert_eq!(INDICATION.swap(2, Ordering::Relaxed), 1);
        }
        0x7c => {
            assert_eq!(CLOCK.load(Ordering::Relaxed), 3);
            assert_eq!(bytes::<10>(b), *b"Dygma Defy");
            assert_eq!(c, if scenario() >= 18 { 12 } else { 10 });
            if c == 12 {
                assert_eq!(bytes::<2>(b + 10), [b' ', b'1' + (scenario() % 5) as u8]);
            }
        }
        0x78 => assert_eq!(a, 0x03c1),
        0x72 => {
            assert_eq!(
                (read(b + 4), read(c), read(c + 12)),
                (if scenario() >= 18 { 25 } else { 23 }, 1, 6000)
            );
            let mut expected = *b"\x02\x01\x06\x03\x03\x12\x18\x03\x19\xc1\x03\x0b\x09Dygma Defy";
            if scenario() >= 18 {
                expected[11] = 13;
                assert_eq!(
                    bytes::<2>(read(b) + 23),
                    [b' ', b'1' + (scenario() % 5) as u8]
                );
            }
            if saved::resumed() {
                expected[2] = 0x04;
            }
            assert_eq!(bytes::<23>(read(b)), expected);
            write(a, 2u8);
        }
        0x73 => {
            assert_eq!((a, b), (2, 1));
            raise();
        }
        0x4b => {
            if !saved::flash_done() {
                return 5;
            }
            write(a, 2u32);
        }
        0x61 => return packet(a, b),
        0xb1 => assert_eq!((a, b, c, d), (3, 0, 0, 0)),
        0x7e => assert_eq!(bytes::<5>(b), saved::parameters()),
        0xb5 => assert_eq!((a, b), (3, 247)),
        0x7f => {
            assert_eq!(bytes::<5>(c), saved::parameters());
            if scenario() >= 18 {
                saved::distribute_keys(d);
            }
            let local = read(d + 12);
            let peer = read(d + 28);
            assert_eq!(
                bytes::<64>(local),
                Exchange::new(&[1; 32]).unwrap().public()
            );
            write(peer, Exchange::new(&[2; 32]).unwrap().public());
            PUBLIC.store(peer, Ordering::Relaxed);
        }
        0x81 => {
            let expected = Exchange::new(&[2; 32])
                .unwrap()
                .finish(&Exchange::new(&[1; 32]).unwrap().public())
                .unwrap();
            assert!(bytes::<32>(b) == *expected);
        }
        0x80 => {
            assert_eq!((a, b), (3, 1));
            assert!(bytes::<6>(c) == *b"123780");
            PHASE.store(6, Ordering::Relaxed);
            raise();
        }
        0xae => {
            assert_eq!((a, read(b), read(b + 4)), (3, 0x1000a, 0));
            assert_eq!(u16::from_le_bytes(bytes(read(b + 8))), 29);
            let mut expected = [0; 29];
            if matches!(SENT.fetch_add(1, Ordering::Relaxed), 1 | 3) {
                expected[3] = 8;
            }
            assert_eq!(bytes::<29>(read(b + 12)), expected);
        }
        0x76 => return 8,
        _ => exit(80),
    }
    0
}
