use super::*;
use core::{cell::Cell, mem::MaybeUninit};
use embassy_futures::block_on;
use image::journal::volume::{CAPACITY, Volume, ram::Ram};

pub(crate) fn run(runtime: &mut Runtime, slot: &mut MaybeUninit<Journal>) {
    let media = cortex_m::singleton!(: Ram=Ram([255;CAPACITY])).unwrap();
    setup((&mut media.0[..image::SIZE]).try_into().unwrap());
    session(media, runtime, slot, false);
    assert_eq!(media.0[1896], 42);
    assert_eq!(
        &media.0[..image::SIZE],
        &media.0[image::SIZE..2 * image::SIZE]
    );
    assert!(media.0[2 * image::SIZE..].iter().all(|&b| b == 255));
    *runtime = Runtime::default();
    session(media, runtime, slot, true);
    crate::memory::print(format_args!("volume cold read complete"));
}

#[inline(never)]
fn session(media: &mut Ram, runtime: &mut Runtime, slot: &mut MaybeUninit<Journal>, cold: bool) {
    let (focus, volume) = block_on(Volume::open(media, runtime, slot)).unwrap();
    wired_session(focus, volume, cold);
}

#[inline(never)]
fn wired_session(focus: &mut Focus, volume: Volume<'_, &mut Ram>, cold: bool) {
    let clock = Cell::new(0);
    block_on(volume.drive(
        || clock.get(),
        async |pump| {
            run_usb(focus, pump, &clock, cold);
        },
    ));
}
#[inline(never)]
fn run_usb(
    focus: &mut Focus,
    pump: &image::journal::volume::Pump<'_>,
    clock: &Cell<u32>,
    cold: bool,
) {
    let tickets = Cell::new(0);
    let idle = Cell::new(false);
    let mut session = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        let progress = pump(input, cx);
        idle.set(progress == Progress::Idle);
        match progress {
            Progress::Submitted(ticket) => tickets.set(ticket),
            Progress::Idle | Progress::Wait(_) | Progress::More => (),
            _ => panic!("{progress:?} {}", tickets.get()),
        }
    });
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let traffic = Traffic {
        expected_cdc: Some(if cold { b"42 \r\n.\r\n" } else { b"\r\n.\r\n" }),
        ..Default::default()
    };
    let mut usb = Usb::new([0; 2], &events, &Power);
    usb.set_replay_focus(&mut session);
    let mut transport = pin!(usb.run_replay(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let mut sockets = pin!(bridge.run(Completion(&ONE), Completion(&TWO), || 1));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(sockets.as_mut().poll(&mut cx).is_pending());
    for _ in 0..6 {
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    }
    assert!(traffic.initial_layer.get());
    let mut blocked = !cold;
    traffic.input.set(if cold {
        b"led.brightness\n"
    } else {
        b"led.brightness 42\n"
    });
    for turn in 0..8192 {
        if turn == 8 {
            clock.set(1001);
        }
        traffic.pause.set(blocked);
        arrive();
        assert!(transport.as_mut().poll(&mut cx).is_pending());
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
        if cold {
            assert_eq!(tickets.get(), 0);
            if traffic.output_len.get() == 8 {
                return;
            }
        } else if tickets.get() == 70 && idle.get() {
            if blocked {
                blocked = false;
                assert_eq!(traffic.output_len.get(), 0);
            }
            if traffic.output_len.get() == 5 {
                crate::memory::print(format_args!(
                    "volume save complete in {} paired turns",
                    turn + 1
                ));
                return;
            }
        }
    }
    panic!()
}
