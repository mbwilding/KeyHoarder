use super::*;

const COPY: u64 = 34;
const BATTERY: usize = 1659;
const INTERVAL: usize = 1895;

#[inline(never)]
fn seed(runtime: &mut Runtime, journal: &mut Journal, brightness: u8) {
    *runtime = Runtime::default();
    let (focus, mut controller) = runtime.open(journal).unwrap();
    for line in [
        b"wireless.battery.savingMode 255".as_slice(),
        b"hardware.keyscanInterval 255",
        if brightness == 0 {
            b"led.brightness 0"
        } else {
            b"led.brightness 1"
        },
    ] {
        for &byte in line {
            assert!(focus.push_stream(byte).is_none());
        }
        assert_eq!(
            focus.push_stream(b'\n').unwrap().next_packet(64),
            b"\r\n.\r\n"
        );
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
    brightness: u8,
    cut: u64,
) {
    assert_eq!(focus.saving_mode(), 0);
    assert_eq!(focus.take_keyscan_interval(), None);
    events.set_configured(true);
    let traffic = Traffic {
        verify_cdc: Some(if brightness == 0 {
            |offset, bytes| {
                assert_eq!(offset, 0);
                assert_eq!(bytes, b"15 \r\n.\r\n");
            }
        } else {
            |offset, bytes| {
                assert_eq!(offset, 0);
                assert_eq!(bytes, b"255 \r\n.\r\n");
            }
        }),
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
    traffic.input.set(b"hardware.keyscanInterval\n");
    for t in 0..1024 {
        storage.clock.set(t * 1001);
        storage.polled.set(false);
        for side in SIDES {
            assert_eq!(input(&mut pair, side, 40, &[75]), Receive::Accepted(7));
        }
        assert_eq!(
            pair.poll_usb(events, 1000 + t as u64 * 1000),
            [Ok(Some(40)); 2]
        );
        traffic.pause.set(t < 8);
        assert!(transport.as_mut().poll(&mut cx).is_pending());
        if t == 7 {
            assert!(!traffic.pause.get());
        }
        if t < 8 {
            assert_eq!(traffic.output_len.get(), 0);
        }
        if cut != 0 && storage.tickets.get() == cut {
            return;
        }
        if cut == 0 && storage.idle.get() && traffic.replies.get() == 1 {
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
fn check(runtime: &mut Runtime, journal: &mut Journal, brightness: u8, cut: u64) {
    seed(runtime, journal, brightness);
    let interval = if brightness == 0 { 15 } else { 255 };
    for at in [cut, 0] {
        *runtime = Runtime::default();
        boot(
            &Events::new(),
            runtime.open_with_side_defaults(journal).unwrap(),
            brightness,
            at,
        );
        let data = journal.selected();
        let repaired = at == 0 || at > 2 * COPY;
        assert_eq!(data[BATTERY], if repaired { 0 } else { 255 });
        assert_eq!(data[INTERVAL], if repaired { interval } else { 255 });
        assert_eq!(data[INTERVAL + 1], brightness);
    }
    assert!(!journal.recovering());
}

pub fn run(runtime: &mut Runtime, all: bool) {
    let mut checked = 0;
    for brightness in [0, 1] {
        for cut in 1..=3 * COPY {
            if all || matches!(cut, 1 | 34 | 35 | 68 | 69 | 102) {
                check(runtime, &mut Journal::factory(), brightness, cut);
                checked += 1;
            }
        }
    }
    print(format_args!(
        "startup recovered {checked} interrupted repairs"
    ));
}
