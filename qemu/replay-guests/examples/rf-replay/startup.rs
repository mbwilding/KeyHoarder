use super::*;

const COPY: u64 = 34;
const MOUSE_DELAY: usize = 1650;
const ACCEL_DELAY: usize = 1653;
const HOLD_TIMEOUT: usize = 4455;
const BATTERY: usize = 1659;
const INTERVAL: usize = 1895;

#[derive(Clone, Copy)]
enum Profile {
    Side(u8),
    Timings,
}

impl Profile {
    fn brightness(self) -> u8 {
        match self {
            Self::Side(value) => value,
            Self::Timings => 0,
        }
    }

    fn query(self) -> &'static [u8] {
        match self {
            Self::Side(_) => b"hardware.keyscanInterval\n",
            Self::Timings => b"mouse.speedDelay\nqukeys.holdTimeout\nmouse.accelDelay\n",
        }
    }

    fn expected(self, previous: u64, cut: u64) -> &'static [u8] {
        match self {
            Self::Side(0) => b"15 \r\n.\r\n",
            Self::Side(_) => b"255 \r\n.\r\n",
            Self::Timings if cut != 0 => b"1 \r\n.\r\n250 \r\n.\r\n64 \r\n.\r\n\r\n.\r\n\r\n.\r\n",
            Self::Timings if previous <= 2 * COPY => b"1 \r\n.\r\n250 \r\n.\r\n64 \r\n.\r\n",
            Self::Timings if previous <= 4 * COPY => b"65281 \r\n.\r\n250 \r\n.\r\n65344 \r\n.\r\n",
            Self::Timings => b"1 \r\n.\r\n306 \r\n.\r\n65344 \r\n.\r\n",
        }
    }
}

#[inline(never)]
fn seed(runtime: &mut Runtime, journal: &mut Journal, profile: Profile) {
    let brightness = profile.brightness();
    *runtime = Runtime::default();
    let (focus, mut controller) = runtime.open(journal).unwrap();
    let mut set = |line: &[u8]| {
        for &byte in line {
            assert!(focus.push_stream(byte).is_none());
        }
        assert_eq!(
            focus.push_stream(b'\n').unwrap().next_packet(64),
            b"\r\n.\r\n"
        );
    };
    if matches!(profile, Profile::Timings) {
        set(b"mouse.speedDelay 255 255");
        set(b"mouse.accelDelay 255 255");
        set(b"qukeys.holdTimeout 255 255");
    }
    for line in [
        b"wireless.battery.savingMode 255".as_slice(),
        b"hardware.keyscanInterval 255",
        if brightness == 0 {
            b"led.brightness 0"
        } else {
            b"led.brightness 1"
        },
    ] {
        set(line);
    }
    for t in 0..512 {
        if controller.journal().recovering() {
            let data = controller.journal().selected();
            assert_eq!(data[BATTERY], 255);
            assert_eq!(&data[INTERVAL..=INTERVAL + 1], &[255, brightness]);
            return;
        }
        controller.poll(&mut Input::Live(focus), t * 1001);
    }
    panic!("seed");
}

#[inline(never)]
fn boot(
    events: &Events,
    (focus, controller): (&mut Focus, Controller<'_>),
    profile: Profile,
    previous: u64,
    cut: u64,
) {
    assert_eq!(focus.saving_mode(), 0);
    assert_eq!(focus.take_keyscan_interval(), None);
    events.set_configured(true);
    let expected = profile.expected(previous, cut);
    let traffic = Traffic {
        expected_cdc: Some(expected),
        ..Default::default()
    };
    let storage = Storage::new(controller, cut);
    let mut session = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        storage.service(input, cx)
    });
    let mut usb = Usb::new([0; 2], events, &Power);
    usb.set_replay_focus(&mut session);
    let mut transport = pin!(usb.run_replay(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let mut cx = Context::from_waker(Waker::noop());
    let mut pair = Pair::default();
    connect(&mut pair, events);
    traffic.input.set(profile.query());
    let mut editing = false;
    for t in 0..1600 {
        let ticket = storage.tickets.get();
        if matches!(profile, Profile::Timings) && cut != 0 && ticket == COPY + 1 && !editing {
            assert_eq!(traffic.replies.get(), 3);
            traffic
                .input
                .set(b"mouse.speedDelay 1 0\nqukeys.holdTimeout 50 1\n");
            editing = true;
        }
        storage.clock.set(t * 1001);
        storage.begin_turn(false);
        for side in SIDES {
            assert_eq!(input(&mut pair, side, 40, &[75]), Receive::Accepted(7));
        }
        assert_eq!(
            pair.poll_usb(events, 1000 + t as u64 * 1000),
            [Ok(Some(40)); 2]
        );
        traffic.pause.set(t < 8 || (editing && ticket < 2 * COPY));
        assert!(transport.as_mut().poll(&mut cx).is_pending());
        if t == 7 {
            assert!(!traffic.pause.get());
        }
        if t < 8 {
            assert_eq!(traffic.output_len.get(), 0);
        }
        if editing && ticket == 2 * COPY - 1 {
            assert!(!traffic.pause.get());
            assert_eq!(traffic.replies.get(), 3);
        }
        if cut != 0 && storage.tickets.get() == cut {
            if cut > 2 * COPY {
                assert_eq!(traffic.output_len.get(), expected.len());
            }
            return;
        }
        if cut == 0 && storage.idle.get() && traffic.output_len.get() == expected.len() {
            return;
        }
    }
    panic!(
        "repair cut {cut} tickets {} replies {}",
        storage.tickets.get(),
        traffic.replies.get()
    );
}

#[inline(never)]
fn check(runtime: &mut Runtime, journal: &mut Journal, profile: Profile, cut: u64) {
    let brightness = profile.brightness();
    seed(runtime, journal, profile);
    let interval = if brightness == 0 { 15 } else { 255 };
    for at in [cut, 0] {
        *runtime = Runtime::default();
        boot(
            &Events::new(),
            runtime.open_with_plugin_defaults(journal).unwrap(),
            profile,
            cut,
            at,
        );
        let data = journal.selected();
        let repaired = at == 0 || at > 2 * COPY;
        assert_eq!(data[BATTERY], if repaired { 0 } else { 255 });
        assert_eq!(data[INTERVAL], if repaired { interval } else { 255 });
        assert_eq!(data[INTERVAL + 1], brightness);
        if matches!(profile, Profile::Timings) {
            let expected = if cut > 4 * COPY {
                [1, 0xff40, 306]
            } else if repaired {
                [0xff01, 0xff40, 0xfffa]
            } else {
                [u16::MAX; 3]
            };
            assert_eq!(
                [MOUSE_DELAY, ACCEL_DELAY, HOLD_TIMEOUT]
                    .map(|offset| u16::from_le_bytes([data[offset], data[offset + 1]])),
                expected
            );
        }
    }
    assert!(!journal.recovering());
}

pub fn run(runtime: &mut Runtime, mode: u32) {
    let (profiles, copies, all, name): (&[Profile], u64, bool, &str) = match mode {
        2 | 3 => (
            &[Profile::Side(0), Profile::Side(1)],
            3,
            mode == 2,
            "startup",
        ),
        4 | 5 => (&[Profile::Timings], 5, mode == 4, "timings"),
        _ => panic!("startup mode {mode}"),
    };
    let mut checked = 0;
    for &profile in profiles {
        for cut in 1..=copies * COPY {
            if all || cut % COPY <= 1 {
                check(runtime, &mut Journal::factory(), profile, cut);
                checked += 1;
            }
        }
    }
    print(format_args!(
        "{name} recovered {checked} interrupted repairs"
    ));
}
