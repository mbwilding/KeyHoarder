use super::*;
use core::{
    pin::pin,
    task::{Context, Waker},
};
use dygma_neuron_wireless::Usb;
use hid_reports::Key;
#[path = "profile.rs"]
pub(super) mod profile;
#[path = "sustained.rs"]
mod sustained;
#[path = "../spis-replay/traffic.rs"]
mod traffic;
#[path = "../spis-replay/usb.rs"]
mod usb;

#[inline(never)]
#[unsafe(no_mangle)]
fn burst_start() {
    core::hint::black_box(111);
}

fn pair(bytes: [&[u8]; 2]) {
    for (i, data) in bytes.into_iter().enumerate() {
        handoff::receive(i, data, false);
    }
    put(PEND, MASK[0] | MASK[1]);
}

pub(super) fn run(stress: bool) -> ! {
    let p = unsafe { embassy_nrf::Peripherals::steal() };
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let traffic = usb::Traffic::default();
    let mut device = Usb::new([0; 2], &events, &traffic::Power);
    let mut transport = pin!(device.run(usb::DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    // USB startup queues the factory lighting.
    assert!(
        transport
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    drain(&bridge);
    let mut sockets =
        pin!(bridge.run(one, two, || embassy_time::Instant::now().as_millis() as u32));
    let mut service = || {
        assert!(
            sockets
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        )
    };
    let mut usb = || {
        traffic::pump(&traffic.input, &traffic.replies, &traffic.event);
        assert!(
            transport
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        )
    };
    for _ in 0..6 {
        service();
        usb();
    }
    assert_eq!(
        traffic::events(),
        (1, Some(config_protocol::Event::Layer(0)))
    );
    if stress {
        sustained::run(&traffic, &mut service, &mut usb);
    }
    pair([&[0xff; 2]; 2]);
    service();
    for base in BASE {
        check(base, 0x82);
    }
    events.set_configured(false);
    bridge.tick(1, [true; 2]);
    events.set_configured(true);
    bridge.tick(1, [true; 2]);
    pair([&[0xff; 2]; 2]);
    for base in BASE {
        assert_eq!(get(base + RELEASE), 0);
    }
    service();
    for expected in [52, dygma_protocol::BATTERY_SAVING] {
        for base in BASE {
            check(base, 0x85);
        }
        pair([&[2, 2]; 2]);
        service();
        for base in BASE {
            assert_eq!(get(base + 0x548), 34);
            let tx = get(base + 0x544) as *const u8;
            let slot = unsafe { &*tx.add(2).cast::<[u8; 32]>() };
            let packet = dygma_protocol::Packet::from_spi_slot(slot).unwrap();
            assert_eq!(packet.command, expected);
            if expected == dygma_protocol::BATTERY_SAVING {
                assert_eq!(packet.payload, &[1]);
            }
        }
        pair([&[0xff; 34]; 2]);
        service();
    }
    for _ in 0..6 {
        usb();
    }
    traffic::load(traffic::Script::colors());
    let frames = [1, 2].map(|id| frames::frame(id, HAS_KEYS, &[1, 0, 0, 0, 0], 4));
    let reports = traffic.reports.get();
    pair([&[2, 1]; 2]);
    usb();
    for base in BASE {
        check(base, 0x80);
    }
    pair([&[0xff; 2]; 2]);
    usb();
    for base in BASE {
        check(base, 0x80);
    }
    burst_start();
    pair([&frames[0], &frames[1]]);
    for base in BASE {
        check(base, 0x80);
    }
    let mut previous = [false; 2];
    let mut edges = [0; 2];
    for _ in 0..16 {
        service();
        let before = traffic.reports.get();
        usb();
        if traffic.reports.get() != before {
            let report = traffic.keyboard.get();
            let pressed = [Key::Esc, Key::Backspace].map(|key| {
                let code = key as usize;
                report[2 + code / 8] & (1 << (code % 8)) != 0
            });
            let changed = [0, 1].map(|i| previous[i] != pressed[i]);
            assert_ne!(changed[0], changed[1]);
            edges[usize::from(changed[1])] += 1;
            previous = pressed;
        }
    }
    assert_eq!(edges, [4, 4]);
    assert_eq!(traffic.reports.get() - reports, 8);
    assert!(!traffic.keys_down.get());
    assert!(traffic.replies.get() > 0);
    pair([&[0xff; 2]; 2]);
    service();
    for base in BASE {
        check(base, 0x85);
    }
    pair([&[2, 2]; 2]);
    service();
    for base in BASE {
        assert_eq!(get(base + RELEASE), 1);
        assert_eq!(get(base + 0x548), 34);
        let tx = get(base + 0x544) as *const u8;
        let slot = unsafe { &*tx.add(2).cast::<[u8; 32]>() };
        let packet = dygma_protocol::Packet::from_spi_slot(slot).unwrap();
        assert_eq!(packet.device, 5);
        assert!(matches!(packet.command, 20 | 21 | 23..=25));
    }
    passed()
}
