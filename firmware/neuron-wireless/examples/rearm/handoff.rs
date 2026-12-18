use super::*;
use core::{
    pin::pin,
    ptr,
    task::{Context, Poll, Waker},
};
use defy_core::controller::Controller;
use neuron_wireless::wired::Socket;

fn receive(i: usize, data: &[u8], overflow: bool) {
    let base = BASE[i];
    assert_eq!(get(base + RELEASE), 1);
    assert!(data.len() <= get(base + 0x538) as usize);
    unsafe { ptr::copy_nonoverlapping(data.as_ptr(), get(base + 0x534) as *mut u8, data.len()) };
    put(base + 0x53c, data.len() as u32);
    put(base + 0x440, if overflow { 3 } else { 0 });
    put(base + RELEASE, 0);
    put(base + END, 1);
    put(base + ACQUIRED, get(base + 0x400));
}

pub(super) fn run() -> ! {
    let p = unsafe { embassy_nrf::Peripherals::steal() };
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    for (i, mut bus) in [one, two].into_iter().enumerate() {
        let base = BASE[i];
        let port = [Port::One, Port::Two][i];
        let pend = || put(PEND, MASK[i]);
        let mut controller = Controller::default();
        controller.finish_link(port, 0, &[2, 0]).unwrap();
        let mut rx = [0; MAX_TRANSFER];
        let mut cx = Context::from_waker(Waker::noop());
        put(base + 0x400, 0);
        bus.prepare(controller.rearm(port));
        {
            let mut grant = pin!(bus.exchange(controller.response(port), &mut rx));
            assert!(grant.as_mut().poll(&mut cx).is_pending());
            assert_eq!(get(base + ACQUIRE), 1);
            put(base + 0x400, 1);
            put(base + ACQUIRED, 1);
            pend();
            assert!(grant.as_mut().poll(&mut cx).is_pending());
            check(base, 0x82);
            let original = get(base + 0x534);
            receive(i, &[2, 1], false);
            pend();
            check(base, 0x80);
            assert_ne!(original, get(base + 0x534));
            let frame = frames::frame(i as u8 + 1, HAS_KEYS, &[1, 0, 0, 0, 0], 4);
            receive(i, &frame, false);
            // A stale IRQ must not consume the latched second END.
            pend();
            assert_eq!(get(base + END), 1);
            assert_eq!(grant.as_mut().poll(&mut cx), Poll::Ready(Some(2)));
        }
        assert_eq!(rx[..2], [2, 1]);
        controller.finish_link(port, 1, &rx[..2]).unwrap();
        bus.prepare(controller.rearm(port));
        {
            let mut data = pin!(bus.exchange(controller.response(port), &mut rx));
            assert!(data.as_mut().poll(&mut cx).is_pending());
            pend();
            check(base, 0x80);
            assert_eq!(data.as_mut().poll(&mut cx), Poll::Ready(Some(MAX_TRANSFER)));
        }
        assert_eq!(
            rx,
            frames::frame(i as u8 + 1, HAS_KEYS, &[1, 0, 0, 0, 0], 4)
        );
        controller.finish_link(port, 1, &rx).unwrap();
        for _ in 0..4 {
            controller.dispatch_next(port).unwrap().unwrap();
        }
        assert!(controller.dispatch_next(port).is_none());
        bus.prepare(controller.rearm(port));
        {
            let mut bad = pin!(bus.exchange(controller.response(port), &mut rx));
            assert!(bad.as_mut().poll(&mut cx).is_pending());
            put(base + 0x400, 0);
            receive(i, &[2, 1], true);
            pend();
            assert!(bad.as_mut().poll(&mut cx).is_pending());
            assert_eq!(get(base + RELEASE), 0);
            put(base + 0x400, 1);
            put(base + ACQUIRED, 1);
            pend();
            assert_eq!(bad.as_mut().poll(&mut cx), Poll::Ready(None));
            assert_eq!(get(base + RELEASE), 0);
        }
        controller.finish_link(port, 1, &[]).unwrap();
        bus.prepare(controller.rearm(port));
        {
            let mut read = pin!(bus.exchange(controller.response(port), &mut rx));
            assert!(read.as_mut().poll(&mut cx).is_pending());
            check(base, 0x81);
            receive(i, &[2, 2], false);
            pend();
            assert_eq!(get(base + RELEASE), 0);
            assert_eq!(read.as_mut().poll(&mut cx), Poll::Ready(Some(2)));
        }
        assert_eq!(rx[..2], [2, 2]);
        controller.finish_link(port, 1, &rx[..2]).unwrap();
        bus.prepare(controller.rearm(port));
        {
            let mut stale = pin!(bus.exchange(controller.response(port), &mut rx));
            assert!(stale.as_mut().poll(&mut cx).is_pending());
            let tx = controller.response(port);
            assert_eq!(tx.len(), 2 + SLOT_SIZE);
            assert_eq!(get(base + 0x548) as usize, tx.len());
            for (offset, byte) in tx.iter().enumerate() {
                let ptr = get(base + 0x544) as *const u8;
                assert_eq!(unsafe { read_volatile(ptr.add(offset)) }, *byte);
            }
            put(0x20004504, 32768);
            receive(i, &[2, 1], false);
            pend();
            assert_eq!(get(base + RELEASE), 0);
            assert_eq!(stale.as_mut().poll(&mut cx), Poll::Ready(Some(2)));
            put(0x20004504, 33);
        }
    }
    passed()
}
