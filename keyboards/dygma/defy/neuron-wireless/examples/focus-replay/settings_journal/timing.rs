#[path = "stagger.rs"]
mod stagger;
use super::*;
use image::volume::Pump;
use stagger::{Arrival, Schedule};

pub(super) fn run(media: &mut Ram, runtime: &mut Runtime) {
    if stagger::ENABLED {
        let mut count = None;
        for arrival in [
            Arrival::Paired,
            Arrival::Before(false),
            Arrival::Before(true),
            Arrival::After(false),
            Arrival::After(true),
        ] {
            let turns = session(media, runtime, None, arrival);
            assert_eq!(*count.get_or_insert(turns), turns);
            cold_read(media, runtime);
            reset(media, runtime);
        }
        crate::memory::print(format_args!(
            "matched staggered volume timing for {} turns",
            count.unwrap()
        ));
        return;
    }
    let initial = media.0[1896];
    let turns = session(media, runtime, None, Arrival::Paired);
    cold_read(media, runtime);
    reset(media, runtime);
    assert_eq!(session(media, runtime, Some(turns), Arrival::Paired), turns);
    assert_eq!(media.0[1896], initial);
    crate::memory::print(format_args!(
        "matched volume timing for {turns} paired turns"
    ));
}

fn cold_read(media: &mut Ram, runtime: &mut Runtime) {
    assert_eq!(media.0[1896], 42);
    *runtime = Runtime::default();
    let (cold, _) = block_on(Volume::open(&mut *media, runtime)).unwrap();
    for &b in b"led.brightness" {
        assert!(cold.push_stream(b).is_none());
    }
    assert_eq!(
        cold.push_stream(b'\n').unwrap().next_packet(64),
        b"42 \r\n.\r\n"
    );
}

fn reset(media: &mut Ram, runtime: &mut Runtime) {
    media.0.fill(255);
    setup(&mut media.0);
    *runtime = Runtime::default();
}

#[inline(never)]
fn session(
    media: &mut Ram,
    runtime: &mut Runtime,
    baseline: Option<usize>,
    arrival: Arrival,
) -> usize {
    let schedule = Schedule {
        arrival,
        pending: Cell::new(false),
    };
    let clock = Cell::new(0);
    if stagger::ENABLED {
        let (focus, volume) = block_on(Volume::open(
            stagger::Media {
                ram: media,
                schedule: &schedule,
            },
            runtime,
        ))
        .unwrap();
        return block_on(volume.drive(
            || clock.get(),
            async |pump| measure(focus, pump, &clock, baseline, &schedule),
        ));
    }
    let (focus, volume) = block_on(Volume::open(media, runtime)).unwrap();
    block_on(volume.drive(
        || clock.get(),
        async |pump| measure(focus, pump, &clock, baseline, &schedule),
    ))
}

#[inline(never)]
fn measure(
    focus: &mut Focus,
    pump: &Pump<'_>,
    clock: &Cell<u32>,
    baseline: Option<usize>,
    schedule: &Schedule,
) -> usize {
    let ticket = Cell::new(0);
    let idle = Cell::new(false);
    let mut session = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        let reading = stagger::ENABLED && schedule.pending.get();
        let progress = pump(input, cx);
        if reading {
            schedule.end();
        }
        idle.set(progress == Progress::Idle);
        match progress {
            Progress::Submitted(id) => {
                assert_eq!(ticket.get() + 1, id);
                ticket.set(id);
            }
            Progress::Wait(_) | Progress::More | Progress::Idle => (),
            _ => panic!("{progress:?}"),
        }
    });
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let traffic = Traffic {
        expected_cdc: Some(b"\r\n.\r\n"),
        ..Default::default()
    };
    let mut usb = Usb::new([0; 2], &events, &Power);
    usb.set_replay_focus(&mut session);
    let mut transport = pin!(usb.run_replay(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let keys = [1, 2].map(|id| {
        [1, 0].map(|bit| frames::frame(id, dygma_protocol::HAS_KEYS, &[0, bit * 4, 0, 0, 0], 1))
    });
    let left = Cell::new(&[2, 1][..]);
    let right = Cell::new(&[2, 1][..]);
    let now = Cell::new(0);
    let mut sockets = pin!(bridge.run(
        typing::Half {
            ready: &ONE,
            frame: &left
        },
        typing::Half {
            ready: &TWO,
            frame: &right
        },
        || now.get()
    ));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(sockets.as_mut().poll(&mut cx).is_pending());
    for _ in 0..6 {
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    }
    assert!(traffic.initial_layer.get());
    traffic.input.set(b"led.brightness 42\n");
    let initial = traffic.keyboard_reports.get();
    traffic.blocked.set(true);
    begin();
    let mut turns = 0;
    loop {
        if turns == 8 {
            assert!(traffic.blocked_polls.get() > 0);

            clock.set(if baseline.is_some() { 1000 } else { 1001 });
        }
        for (frame, rows) in [(&left, &keys[0]), (&right, &keys[1])] {
            frame.set(match turns % 64 {
                1 => &rows[0][..34],
                5 => &rows[1][..34],
                _ => &[2, 1],
            });
        }
        now.set(turns as u32);
        bridge.tick(now.get(), [true; 2]);
        traffic.pause.set(true);
        let before = ticket.get();
        if stagger::ENABLED {
            schedule.start();
        } else {
            arrive();
        }
        assert!(transport.as_mut().poll(&mut cx).is_pending());
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
        if turns >= 8 {
            assert!(!traffic.pause.get());
            assert_eq!(traffic.blocked_polls.get(), turns - 1);
        }
        if ticket.get() != before {
            packet();
        }
        turns += 1;
        if let Some(end) = baseline {
            assert_eq!(ticket.get(), 0);
            if turns == end {
                break;
            }
        } else if ticket.get() == 34 && idle.get() {
            break;
        }
        assert!(turns < 4096);
    }
    finish();
    assert_eq!(traffic.output_len.get(), 0);
    assert_eq!(traffic.keyboard_reports.get(), initial);
    assert!(!traffic.pause.get());
    traffic.blocked.set(false);
    for _ in 0..512 {
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    }
    crate::memory::print(format_args!(
        "requests={} blocked={} reports={} held={}",
        ticket.get(),
        traffic.blocked_polls.get(),
        traffic.keyboard_reports.get(),
        traffic.keys_down.get()
    ));
    assert_eq!(traffic.output_len.get(), 5);
    assert!(!traffic.keys_down.get());
    assert_eq!(
        traffic.keyboard_reports.get() - initial,
        4 * turns.div_ceil(64)
    );
    turns
}
