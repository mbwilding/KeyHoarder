#![no_std]
#![no_main]

#[path = "common/semihost.rs"]
mod semihost;
#[path = "spis-replay/usb.rs"]
mod usb;
use config_protocol::{Request, Response, Table, encode, frames};
use core::{
    pin::pin,
    task::{Context, Waker},
};
use dygma_neuron_wireless::{Events, Usb, bridge::Bridge, connection::rf::Pair};
use dygma_protocol::{
    HAS_KEYS, MAX_RF_SIZE, Packet, Side,
    rf::{QUEUE_CAPACITY, Receive, Transmit, side_device},
};
use embassy_nrf as _;
use semihost::print;
use usb::{DriverMock, Traffic};

struct Power;
impl dygma_neuron_wireless::vbus::SessionPower for Power {
    fn begin_session(&self) -> bool {
        true
    }
    fn take_removal(&self) -> bool {
        false
    }
}

const SIDES: [Side; 2] = [Side::Left, Side::Right];
const SLICE: usize = config_protocol::MAX_CHUNK;
const FRAME: usize = config_protocol::REPORT;

/// Configuration OUT frames for a macro table write and its read back, and the expected
/// IN frames: one acknowledgement, then the table slice.
struct Config {
    write: &'static [u8],
    read: &'static [u8],
    expected: &'static [u8],
    acknowledged: usize,
    total: usize,
}

fn push(id: u16, bytes: &[u8], out: &mut [u8]) -> usize {
    let mut len = 0;
    for frame in frames(id, false, bytes) {
        out[len..len + FRAME].copy_from_slice(&frame);
        len += FRAME;
    }
    len
}

fn config() -> Config {
    let slice = [255; SLICE];
    let write = cortex_m::singleton!(: [u8; 9 * FRAME] = [0; 9 * FRAME]).unwrap();
    let read = cortex_m::singleton!(: [u8; FRAME] = [0; FRAME]).unwrap();
    let expected = cortex_m::singleton!(: [u8; 9 * FRAME] = [0; 9 * FRAME]).unwrap();
    let request = Request::WriteTable {
        table: Table::Macros,
        offset: 0,
        data: &slice,
    };
    let mut buf = [0; config_protocol::MAX_MESSAGE];
    let written = push(1, encode(&request, &mut buf).unwrap(), write);
    let request = Request::ReadTable {
        table: Table::Macros,
        offset: 0,
        len: SLICE as u16,
    };
    assert_eq!(push(2, encode(&request, &mut buf).unwrap(), read), FRAME);
    let acknowledged = push(1, encode(&Response::Done, &mut buf).unwrap(), expected);
    let table = encode(&Response::Table(&slice), &mut buf).unwrap();
    let total = acknowledged + push(2, table, &mut expected[acknowledged..]);
    Config {
        write: &write[..written],
        read,
        expected: &expected[..total],
        acknowledged,
        total,
    }
}

fn input(pair: &mut Pair, side: Side, command: u8, payload: &[u8]) -> Receive {
    let mut buf = [0; MAX_RF_SIZE];
    let frame = Packet {
        device: side_device(side),
        command,
        more: false,
        payload,
    }
    .write_rf(&mut buf)
    .unwrap();
    let (rx, tx) = pair
        .pipe(side)
        .gateway([frame, &[]], 127, 0, |_| panic!())
        .unwrap();
    assert_eq!(tx, Transmit::Idle);
    rx
}

fn connect(pair: &mut Pair, events: &Events) {
    assert_eq!(pair.notify_host(Default::default(), true), [Ok(false); 2]);
    for side in SIDES {
        pair.pipe(side).set_online(true);
    }
    for now in 0..6 {
        for side in SIDES {
            let pipe = pair.pipe(side);
            let (_, tx) = pipe
                .gateway([&[], &[]], 127, MAX_RF_SIZE, |bytes| {
                    Packet::from_rf(bytes).unwrap().0.command
                })
                .unwrap();
            if matches!(now, 2 | 5) {
                assert_eq!(tx, Transmit::Submitted(1));
            } else {
                assert_eq!(tx, Transmit::Idle);
            }
            if now == 5 {
                assert_eq!(input(pair, side, 2, &[]), Receive::Accepted(6));
            }
        }
        assert_eq!(pair.poll_usb(events, now), [Ok((now == 5).then_some(2)); 2]);
    }
    for side in SIDES {
        let mut modes = 0;
        for _ in 0..10 {
            if pair
                .pipe(side)
                .gateway([&[], &[]], 127, MAX_RF_SIZE, |bytes| {
                    let packet = Packet::from_rf(bytes).unwrap().0;
                    if packet.command == 42 {
                        assert_eq!(packet.payload, &[1]);
                        modes += 1;
                    }
                })
                .unwrap()
                .1
                == Transmit::Idle
            {
                break;
            }
        }
        assert_eq!(modes, 1);
    }
}

#[inline(never)]
fn replay(events: &Events, blocked: Side, extra: usize, config: &Config) {
    events.set_configured(true);
    let traffic = Traffic {
        expected_config: Some(config.expected),
        ..Default::default()
    };
    let mut usb = Usb::new([0; 2], events, &Power);
    let driver = DriverMock {
        traffic: &traffic,
        next_in: 0,
    };
    let mut settings = keyboard_settings::Configuration::new();
    settings.model_mut().set_keys(64, &[0xe0]).unwrap();
    settings.model_mut().set_keys(29, &[19]).unwrap();
    let mut transport = pin!(usb.run_with(driver, &mut settings));
    let mut cx = Context::from_waker(Waker::noop());
    let mut poll = || {
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    };
    for _ in 0..6 {
        poll();
    }
    let mut pair = Pair::default();
    connect(&mut pair, events);
    let bridge = Bridge::new(events);
    bridge.tick(0, [false; 2]);
    for (side, rows) in SIDES.into_iter().zip([[0, 0, 0, 0, 1], [0, 4, 0, 0, 0]]) {
        assert_eq!(
            input(&mut pair, side, HAS_KEYS, &rows),
            Receive::Accepted(11)
        );
    }
    assert_eq!(pair.poll_usb(events, 6), [Ok(Some(HAS_KEYS)); 2]);
    for _ in 0..4 {
        poll();
    }
    assert!(traffic.keys_down.get());
    let baseline = traffic.keyboard_reports.get();
    for _ in 0..QUEUE_CAPACITY {
        assert_eq!(input(&mut pair, blocked, 40, &[75]), Receive::Accepted(7));
    }
    traffic.blocked.set(true);
    traffic.input.set(config.write);
    let mut queued = [false; 2];
    let mut releases = [0; 2];
    for turn in 1..=QUEUE_CAPACITY + 1 {
        for (i, side) in SIDES.into_iter().enumerate() {
            if !queued[i] {
                queued[i] = match input(&mut pair, side, HAS_KEYS, &[0; 5]) {
                    Receive::Blocked => false,
                    Receive::Accepted(11) => true,
                    _ => panic!(),
                };
            }
        }
        for (i, callback) in pair
            .poll_usb(events, turn as u64 * 1000)
            .into_iter()
            .enumerate()
        {
            if callback.unwrap() == Some(HAS_KEYS) {
                releases[i] = turn;
            }
        }
        pair.drain_telemetry(events, extra);
        bridge.tick(turn as u32, [false; 2]);
        poll();
    }
    assert_eq!(
        releases,
        SIDES.map(|s| if s == blocked {
            QUEUE_CAPACITY.div_ceil(extra + 1) + 1
        } else {
            1
        })
    );
    assert_eq!(traffic.keyboard_reports.get(), baseline);
    assert!(traffic.blocked_polls.get() > 0);
    for _ in 0..512 {
        poll();
        if traffic.replies.get() != 0 {
            break;
        }
    }
    assert_eq!(traffic.output_len.get(), config.acknowledged);
    traffic.input.set(config.read);
    for _ in 0..512 {
        poll();
        if traffic.output_len.get() >= config.total {
            break;
        }
    }
    assert_eq!(traffic.output_len.get(), config.total);
    assert_eq!(traffic.keyboard_reports.get(), baseline);
    traffic.blocked.set(false);
    for _ in 0..128 {
        poll();
    }
    assert!(traffic.input.get().is_empty());

    assert_eq!(traffic.keyboard_reports.get(), baseline + 2);
    assert!(!traffic.keys_down.get());
    let mut report = [0u8; 30];
    report[0] = 1;
    assert_eq!(traffic.keyboard.get(), report);
    if blocked == Side::Left {
        report[1] = 1;
    } else {
        report[4] = 8;
    }
    assert_eq!(traffic.previous.get(), report);
    print(format_args!(
        "replay {blocked:?} extra {extra} releases {releases:?} replies {}",
        traffic.replies.get()
    ));
}

#[cortex_m_rt::entry]
fn main() -> ! {
    print(format_args!(
        "bytes pair {} events {} usb {} bridge {}",
        size_of::<Pair>(),
        size_of::<Events>(),
        size_of::<Usb>(),
        size_of::<Bridge>()
    ));
    let config = config();
    for side in SIDES {
        for extra in [0, 3, 7, 15] {
            replay(&Events::new(), side, extra, &config);
        }
    }
    success();
    cortex_m::peripheral::SCB::sys_reset()
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    print(format_args!("failed {info}"));
    cortex_m::peripheral::SCB::sys_reset()
}

#[inline(never)]
fn success() {
    print(format_args!("replay passed"));
}
