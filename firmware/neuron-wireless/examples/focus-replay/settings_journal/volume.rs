#[path = "timing.rs"]
mod timing;
use super::*;
use core::cell::Cell;
use embassy_futures::block_on;
use image::volume::{Ram, Runtime, Volume};

pub(crate) fn run() {
    let runtime = cortex_m::singleton!(: Runtime = Runtime::default()).unwrap();
    let media = cortex_m::singleton!(: Ram = Ram::seeded(&[255; image::SIZE])).unwrap();
    if option_env!("DEFY_VOLUME_TRACE").is_some() {
        setup(&mut media.0);
        return timing::run(media, runtime);
    }
    first_save(media);
    session(media, runtime, false);
    assert_eq!(media.0[1896], 42);
    *runtime = Runtime::default();
    session(media, runtime, true);
    crate::memory::print(format_args!("volume cold read complete"));
}

#[inline(never)]
fn first_save(media: &mut Ram) {
    use image::volume::{Provision, provision};
    let mut target = [255; image::SIZE];
    setup(&mut target);
    let result = block_on(provision(media, &target)).unwrap();
    assert!(matches!(result, Provision::Written { .. }));
    assert!(media.0 == target);
    assert_eq!(
        block_on(provision(media, &target)).unwrap(),
        Provision::Unchanged
    );
    let pin = image::volume::fingerprint(&target);
    target.fill(0);
    assert!(block_on(image::volume::read_profile(media, &mut target, &pin)).is_ok());
    assert!(target == media.0);
    crate::memory::print(format_args!("first save and pinned cold read passed"));
}

#[inline(never)]
fn session(media: &mut Ram, runtime: &mut Runtime, cold: bool) {
    let (focus, volume) = block_on(Volume::open(media, runtime)).unwrap();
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
fn run_usb(focus: &mut Focus, pump: &image::volume::Pump<'_>, clock: &Cell<u32>, cold: bool) {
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
        } else if tickets.get() == 34 && idle.get() {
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
