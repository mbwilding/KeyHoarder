#![no_std]
#![no_main]

#[path = "common/semihost.rs"]
mod semihost;
#[path = "spis-replay/traffic.rs"]
mod traffic;
#[path = "spis-replay/usb.rs"]
mod usb;
use core::{
    pin::pin,
    task::{Context, Waker},
};
use defy_protocol::{
    HAS_KEYS, MAX_RF_SIZE, Packet, Side,
    rf::{QUEUE_CAPACITY, Receive, Transmit, side_device},
};
use embassy_nrf as _;
use neuron_wireless::{Events, Usb, connection::rf::Pair, wired::Bridge};
use semihost::print;
use traffic::{Power, line};
use usb::{DriverMock, Traffic};

#[cfg(feature = "settings-replay")]
use core::cell::{Cell, RefCell};
#[cfg(feature = "settings-replay")]
use defy_core::focus::{
    Focus,
    image::{
        journal::{Controller, Journal, Progress, Runtime},
        writer::{Completion, Input},
    },
};

#[cfg(feature = "settings-replay")]
#[path = "rf-replay/startup.rs"]
mod startup;

#[cfg(feature = "settings-replay")]
const MARKERS: bool = option_env!("DEFY_RF_MARKERS").is_some();

#[cfg(feature = "settings-replay")]
struct Storage<'a> {
    controller: RefCell<Controller<'a>>,
    clock: Cell<u32>,
    polled: Cell<bool>,
    idle: Cell<bool>,
    tickets: Cell<u64>,
    boundary: Cell<u64>,
    pending: Cell<Option<(u64, usize)>>,
    cut: u64,
}

#[cfg(feature = "settings-replay")]
impl<'a> Storage<'a> {
    fn new(controller: Controller<'a>, cut: u64) -> Self {
        Self {
            controller: RefCell::new(controller),
            clock: Cell::new(0),
            polled: Cell::new(false),
            idle: Cell::new(false),
            tickets: Cell::new(0),
            boundary: Cell::new(0),
            pending: Cell::new(None),
            cut,
        }
    }
    fn interrupted(&self) -> bool {
        self.cut != 0 && self.boundary.get() == self.cut
    }

    fn transaction(&self, save: &mut Controller<'_>, input: &mut Input<'_>, now: u32) -> Progress {
        use defy_core::focus::image::journal::Operation;
        let Some((ticket, first)) = self.pending.get() else {
            return save.poll_transaction(input, now);
        };
        save.observe(input, now);
        let mut request = save.pending(ticket).unwrap();
        if first == request.units() {
            assert!(save.complete(now, ticket, Completion::Success));
            self.tickets.set(ticket);
            self.pending.set(None);
        } else {
            let stride = match request.operation() {
                Operation::Program { .. } => 64,
                _ => 1,
            };
            let end = (first + stride).min(request.units());
            assert!(request.apply(first..end));
            self.pending.set(Some((ticket, end)));
            self.boundary.set(self.boundary.get() + 1);
        }
        Progress::More
    }

    fn service(&self, input: &mut Input<'_>, cx: &mut Context<'_>) {
        let mut save = self.controller.borrow_mut();
        let now = self.clock.get();
        if self.polled.replace(true) {
            save.observe(input, now);
            return;
        }
        self.idle.set(false);
        let progress = if MARKERS {
            self.transaction(&mut save, input, now)
        } else {
            save.poll_deferred(input, now)
        };
        match progress {
            Progress::Idle => {
                self.idle.set(true);
                return;
            }
            Progress::Wait(_) => return,
            Progress::More => (),
            Progress::Submitted(ticket) => {
                assert_eq!(ticket, self.tickets.get() + 1);
                self.boundary.set(self.boundary.get() + 1);
                if MARKERS {
                    self.pending.set(Some((ticket, 0)));
                } else {
                    self.tickets.set(ticket);
                    if self.interrupted() {
                        return;
                    }
                    assert!(save.complete(now, ticket, Completion::Success));
                }
            }
            p => panic!("journal {p:?}"),
        }
        cx.waker().wake_by_ref();
    }
}

const SIDES: [Side; 2] = [Side::Left, Side::Right];
static INPUT: [u8; 10 + 4 * 2048 + 1] = line(b"macros.map", b" 255");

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
                        assert_eq!(packet.payload, &[0]);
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
fn replay(
    events: &Events,
    blocked: Side,
    extra: usize,
    #[cfg(feature = "settings-replay")] cut: u64,
    #[cfg(feature = "settings-replay")] (focus, controller): (&mut Focus, Controller<'_>),
) {
    events.set_configured(true);
    let traffic = Traffic {
        verify_cdc: Some(|offset, bytes| {
            for (pos, &byte) in (offset..).zip(bytes) {
                let expected = match pos {
                    0..5 => b"\r\n.\r\n"[pos],
                    5..8197 => b"255 "[(pos - 5) % 4],
                    _ => b"\r\n.\r\n"[pos - 8197],
                };
                assert_eq!(byte, expected);
            }
        }),
        ..Default::default()
    };
    let mut usb = Usb::new([0; 2], events, &Power);
    let driver = DriverMock {
        traffic: &traffic,
        next_in: 0,
    };
    #[cfg(feature = "settings-replay")]
    let storage = Storage::new(controller, cut);
    #[cfg(feature = "settings-replay")]
    let mut session = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        storage.service(input, cx)
    });
    #[cfg(feature = "settings-replay")]
    usb.set_replay_focus(&mut session);
    #[cfg(feature = "settings-replay")]
    let mut transport = pin!(usb.run_replay(driver));
    #[cfg(not(feature = "settings-replay"))]
    let mut transport = pin!(usb.run(driver));
    let mut cx = Context::from_waker(Waker::noop());
    let mut poll = || {
        #[cfg(feature = "settings-replay")]
        {
            storage.clock.set(storage.clock.get() + 1);
            storage.polled.set(false);
        }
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
    traffic.input.set(&INPUT);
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
    assert_eq!(traffic.output_len.get(), 5);
    #[cfg(feature = "settings-replay")]
    storage.clock.set(storage.clock.get() + 5000);
    #[cfg(feature = "settings-replay")]
    let mut now = 6_000_000;
    #[cfg(feature = "settings-replay")]
    let mut service = {
        || {
            for side in SIDES {
                assert_eq!(input(&mut pair, side, 40, &[75]), Receive::Accepted(7));
            }
            assert_eq!(pair.poll_usb(events, now), [Ok(Some(40)); 2]);
            now += 1000;
        }
    };
    traffic.input.set(b"macros.map\n");
    for _ in 0..512 {
        #[cfg(feature = "settings-replay")]
        service();
        poll();
        #[cfg(feature = "settings-replay")]
        if storage.interrupted() {
            return;
        }
        if traffic.output_len.get() >= 8202 {
            break;
        }
    }
    assert_eq!(traffic.output_len.get(), 8202);
    assert_eq!(traffic.keyboard_reports.get(), baseline);
    #[cfg(not(feature = "settings-replay"))]
    {
        traffic.blocked.set(false);
        for _ in 0..128 {
            poll();
        }
    }
    #[cfg(feature = "settings-replay")]
    {
        if !MARKERS {
            traffic.blocked.set(false);
        }
        for _ in 0..1024 {
            service();
            poll();
            if storage.interrupted() {
                return;
            }
            if storage.idle.get() && storage.tickets.get() > 0 {
                break;
            }
        }
        assert_eq!(cut, 0);
        assert_eq!(storage.tickets.get(), if MARKERS { 70 } else { 68 });
        if MARKERS {
            assert_eq!(storage.boundary.get(), 142);
            assert_eq!(traffic.keyboard_reports.get(), baseline);
            traffic.blocked.set(false);
            for _ in 0..128 {
                service();
                poll();
            }
        }
        assert!(!storage.controller.borrow().journal().recovering());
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

#[cfg(feature = "settings-replay")]
#[inline(never)]
fn recover(events: &Events, (focus, controller): (&mut Focus, Controller<'_>), new: bool) {
    events.set_configured(true);
    let mut pair = Pair::default();
    connect(&mut pair, events);
    let storage = Storage::new(controller, 0);
    let mut cx = Context::from_waker(Waker::noop());
    for t in 0..512 {
        for side in SIDES {
            assert_eq!(
                input(&mut pair, side, HAS_KEYS, &[0; 5]),
                Receive::Accepted(11)
            );
        }
        assert_eq!(
            pair.poll_usb(events, 1000 + t * 1000),
            [Ok(Some(HAS_KEYS)); 2]
        );
        storage.clock.set(t as u32);
        storage.polled.set(false);
        storage.service(&mut Input::Live(focus), &mut cx);
        if storage.idle.get() {
            break;
        }
    }
    assert!(storage.idle.get());
    for b in b"macros.map" {
        assert!(focus.push_stream(*b).is_none());
    }
    let mut reply = focus.push_stream(b'\n').unwrap();
    let field: &[u8] = if new { b"255 " } else { b"0 " };
    let body = field.len() * 2048;
    let mut sent = 0;
    loop {
        let packet = reply.next_packet(64);
        for &byte in packet {
            let expected = if sent < body {
                field[sent % field.len()]
            } else {
                b"\r\n.\r\n"[sent - body]
            };
            assert_eq!(byte, expected);
            sent += 1;
        }
        if packet.len() < 64 {
            break;
        }
    }
    assert_eq!(sent, body + 5);
}

#[cfg(feature = "settings-replay")]
#[inline(never)]
fn run_journal(runtime: &mut Runtime, side: Side, extra: usize, cut: u64) {
    *runtime = Runtime::default();
    with_journal(runtime, &mut Journal::factory(), side, extra, cut);
}

#[cfg(feature = "settings-replay")]
#[inline(never)]
fn with_journal(runtime: &mut Runtime, journal: &mut Journal, side: Side, extra: usize, cut: u64) {
    replay(
        &Events::new(),
        side,
        extra,
        cut,
        runtime.open(journal).unwrap(),
    );
    if cut == 0 {
        assert!(
            journal.selected()[4474..4474 + 2048]
                .iter()
                .all(|&v| v == 255)
        );
    } else {
        let new = if MARKERS { cut >= 71 } else { cut > 34 };
        assert_eq!(journal.recovering(), new && !(MARKERS && cut == 142));
        *runtime = Runtime::default();
        recover(&Events::new(), runtime.open(journal).unwrap(), new);
    }
    assert!(!journal.recovering());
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
    #[cfg(feature = "settings-replay")]
    let runtime = cortex_m::singleton!(: Runtime = Runtime::default()).unwrap();
    #[cfg(feature = "settings-replay")]
    let mode = unsafe { core::ptr::read_volatile(0x20001000 as *const u32) };
    #[cfg(feature = "settings-replay")]
    if mode >= 2 {
        startup::run(runtime, mode);
        success();
        cortex_m::peripheral::SCB::sys_reset()
    }
    for side in SIDES {
        for extra in [0, 3, 7, 15] {
            #[cfg(not(feature = "settings-replay"))]
            replay(&Events::new(), side, extra);
            #[cfg(feature = "settings-replay")]
            run_journal(runtime, side, extra, 0);
        }
    }
    #[cfg(feature = "settings-replay")]
    {
        let exhaustive = mode == 1;
        let mut checked = 0;
        for cut in 1..=if MARKERS { 142 } else { 68 } {
            let sample = if MARKERS {
                matches!(cut, 70 | 71 | 141 | 142)
            } else {
                matches!(cut, 34 | 35)
            };
            if !exhaustive && !sample {
                continue;
            }
            run_journal(runtime, SIDES[cut as usize % 2], 7, cut);
            checked += 1;
        }
        print(format_args!(
            "journal recovered {checked} interrupted uploads"
        ));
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
