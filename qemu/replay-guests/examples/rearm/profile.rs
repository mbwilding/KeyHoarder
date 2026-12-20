use super::*;
use config_protocol::{Event, Table};
use embassy_futures::yield_now;
use traffic::Script;
use usb::Traffic;
#[cfg(feature = "rearm-tracked")]
#[path = "expiry.rs"]
mod expiry;
#[path = "policy.rs"]
mod policy;
#[path = "stall.rs"]
mod stall;

#[cfg(feature = "rearm-tracked")]
mod socket_wake {
    use core::{
        sync::atomic::{AtomicBool, Ordering},
        task::{RawWaker, RawWakerVTable, Waker},
    };

    static WOKEN: AtomicBool = AtomicBool::new(false);
    fn wake(_: *const ()) {
        WOKEN.store(true, Ordering::Relaxed);
    }
    const RAW: RawWaker = RawWaker::new(
        core::ptr::null(),
        &RawWakerVTable::new(|_| RAW, wake, wake, |_| {}),
    );
    // All clones refer to the same static flag without dereferencing the pointer.
    pub static WAKER: Waker = unsafe { Waker::from_raw(RAW) };

    pub fn take() -> bool {
        WOKEN.swap(false, Ordering::Relaxed)
    }

    pub fn pending() -> bool {
        WOKEN.load(Ordering::Relaxed)
    }

    static TASK: embassy_sync::waitqueue::AtomicWaker = embassy_sync::waitqueue::AtomicWaker::new();

    fn forward(data: *const ()) {
        wake(data);
        TASK.wake();
    }

    const PROXY: RawWaker = RawWaker::new(
        core::ptr::null(),
        &RawWakerVTable::new(|_| PROXY, forward, forward, |_| {}),
    );

    pub fn forwarding(task: &Waker) -> &'static Waker {
        // All clones forward to the single profile task for the lifetime of this guest.
        static WAKER: Waker = unsafe { Waker::from_raw(PROXY) };
        TASK.register(task);
        &WAKER
    }
}

const RTC: usize = 0x20004504;
const STACK_WINDOW: usize = 128 * 1024;
const PAINT: u32 = 0xa55ac33c;
const LIVE: usize = 320;
const TABLE: usize = 32 * 64;
/// Frames in each color map response.
const RESPONSE: usize = 8;
const POLL: &[u8] = &[0xff; 2];

#[path = "../common/semihost.rs"]
mod semihost;
pub(crate) use semihost::print;

fn top() -> usize {
    get(0x80000) as usize
}

#[inline(never)]
fn paint() {
    assert!(cortex_m_rt::heap_start() as usize <= top() - STACK_WINDOW);
    let limit = cortex_m::register::msp::read() as usize;
    for address in (top() - STACK_WINDOW..limit).step_by(4) {
        put(address, PAINT);
    }
}

#[inline(never)]
fn peak() -> usize {
    let mut address = top() - STACK_WINDOW;
    assert_eq!(get(address), PAINT);
    while address < top() && get(address) == PAINT {
        address += 4;
    }
    top() - address
}

pub(crate) fn selected(config: u32) -> bool {
    config & 0xfff == 259
}

#[derive(Clone, Copy, Debug)]
enum Binding {
    Gesture,
    Layer,
    Keypad,
}

#[derive(Clone, Copy)]
struct Workload {
    backlog: usize,
    interval: usize,
    lens_interval: usize,
    binding: Binding,
}

pub(crate) fn run(thread: &'static Executor, case: u32) -> ! {
    #[cfg(feature = "rearm-tracked")]
    if let Some(index) = case.checked_sub(442) {
        expiry::executor::run(thread, index as usize);
    }
    paint();
    thread.spawner().spawn(profile(case).unwrap());
    unsafe { thread.poll() };
    let setup = peak();
    paint();
    unsafe { thread.poll() };
    let active = peak();
    print(format_args!(
        "stack setup={setup} traffic={active} events={}",
        core::mem::size_of::<Events>()
    ));
    assert!(setup > 0 && active > 0);
    unsafe { thread.poll() };
    panic!()
}

#[derive(Default)]
struct Stats {
    keys: usize,
    lens: usize,
    waits: heapless::Vec<u16, LIVE>,
    total_key: usize,
    max_lens: usize,
    last_hold: usize,
    max_hold: usize,
    total_lens: usize,
    caught_up: Option<usize>,
    tables: usize,
    max_config: usize,
}

#[embassy_executor::task]
async fn profile(case: u32) {
    use Binding::*;
    const DRAINS: &[(usize, usize, usize, Binding)] = &[
        (0, 2, 80, Gesture),
        (120, 2, 80, Gesture),
        (240, 4, 80, Gesture),
        (240, 2, 80, Gesture),
        (240, 1, 80, Gesture),
        (0, 1, 80, Gesture),
        (248, 1, 80, Gesture),
        (120, 2, 40, Gesture),
        (0, 1, 40, Gesture),
        (240, 2, 80, Layer),
        (248, 1, 80, Layer),
        (248, 1, 40, Gesture),
        (248, 1, 80, Keypad),
    ];
    #[cfg(feature = "rearm-tracked")]
    let expiry_case = (case as usize).checked_sub(44);
    let drain_case = DRAINS.get(case as usize).copied();
    let p = unsafe { embassy_nrf::Peripherals::steal() };
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let traffic = Traffic::default();
    let mut device = Usb::new([0; 2], &events, &traffic::Power);
    let mut transport = pin!(device.run(usb::DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let now = || embassy_time::Instant::now().as_millis() as u32;
    let mut tick = None;
    let mut sockets = pin!(bridge.run_with_housekeeping(one, two, now, |_, service| {
        let ms = now();
        if tick.replace(ms) != Some(ms) {
            bridge.tick_with_service(ms, [true; 2], service);
        }
    }));
    let waker = Waker::noop();
    #[cfg(feature = "rearm-tracked")]
    let waker = if case >= 294 {
        &socket_wake::WAKER
    } else {
        waker
    };
    let mut service = || {
        assert!(
            sockets
                .as_mut()
                .poll(&mut Context::from_waker(waker))
                .is_pending()
        )
    };
    #[cfg(feature = "rearm-recovery")]
    let mut blocked_since = None;
    let mut usb = || {
        traffic::pump(&traffic.input, &traffic.replies, &traffic.event);
        #[cfg(feature = "rearm-recovery")]
        let before = traffic.blocked_polls.get();
        #[cfg(feature = "rearm-recovery")]
        if blocked_since.is_some_and(|start| now().wrapping_sub(start) >= 1000) {
            #[cfg(feature = "rearm-tracked")]
            if expiry_case.is_none() {
                events.replay_tracked_expiry();
            }
            #[cfg(not(feature = "rearm-tracked"))]
            events.replay_hid_expiry(traffic.keyboard.get(), traffic.pending_keyboard.get());
        }
        assert!(
            transport
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        #[cfg(feature = "rearm-recovery")]
        if traffic.blocked_polls.get() == before {
            blocked_since = None;
        } else {
            blocked_since.get_or_insert_with(now);
        }
    };
    usb();
    bridge.tick(now(), [true; 2]);
    drain(&bridge);
    for _ in 0..6 {
        service();
        usb();
    }
    assert_eq!(traffic::events(), (1, Some(Event::Layer(0))));
    assert_eq!(Script::colors().output(), TABLE);
    let pair = |first: u16, second: u16| {
        let mut keys = [0; 16];
        keys[..2].copy_from_slice(&[first, second]);
        keys[15] = 42;
        keys
    };
    let script = Script::default();
    let script = match drain_case.map(|case| case.3) {
        Some(Gesture) => script.keymap(&pair(41, 54114), 0),
        Some(Layer) => script.keymap(&pair(41, 17451), 65535),
        Some(Keypad) => script.keymap(&[220, 54114, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 221], 0),
        #[cfg(feature = "rearm-tracked")]
        None if case >= 126 => expiry::keymap(script, 220, 221),
        #[cfg(feature = "rearm-tracked")]
        None if expiry_case.is_some() => expiry::keymap(script, 41, 42),
        None => script.keymap(
            &[
                220, 41, 54114, 53852, 17451, 4, 0, 0, 0, 0, 0, 0, 0, 0, 42, 221,
            ],
            0,
        ),
    };
    upload(&traffic, &mut usb, script.default_layer());
    #[cfg(feature = "rearm-tracked")]
    if let Some(index) = expiry_case {
        yield_now().await;
        expiry::measure(index, &events, &traffic, &mut service, &mut usb);
        yield_now().await;
        passed()
    }
    let mut stats = Stats::default();
    let policy_case = (case as usize).checked_sub(DRAINS.len() + 14);
    if policy_case.is_some() {
        let macros = [3, 211, 98, 6, 4, 2, 7, 208, 7, 4, 4, 211, 98, 8, 5, 0, 0];
        upload(
            &traffic,
            &mut usb,
            Script::default().write(Table::Macros, &macros),
        );
    }
    // Each yield marks a separate stack measurement in run().
    yield_now().await;
    if let Some(index) = policy_case {
        policy::measure(index, &traffic, &mut service, &mut usb);
        yield_now().await;
        passed()
    }
    let Some((backlog, interval, lens_interval, binding)) = drain_case else {
        stall::measure(
            case as usize - DRAINS.len(),
            &traffic,
            &mut service,
            &mut usb,
        );
        yield_now().await;
        passed()
    };
    let load = Workload {
        backlog,
        interval,
        lens_interval,
        binding,
    };
    measure_queue(&traffic, &mut service, &mut usb, load, &mut stats);
    yield_now().await;
    stats.waits.sort_unstable();
    print(format_args!(
        "drain backlog={backlog} interval={interval} caught={} live={} sum/p95/max={}/{}/{} lens={} sum/max={}/{} hold_gap={} binding={binding:?} tables={} max_config={}",
        stats.caught_up.unwrap(),
        stats.keys - backlog,
        stats.total_key,
        stats.waits[(LIVE * 95).div_ceil(100) - 1],
        stats.waits[LIVE - 1],
        stats.lens,
        stats.total_lens,
        stats.max_lens,
        stats.max_hold,
        stats.tables,
        stats.max_config
    ));
    if backlog == 248 {
        assert!(stats.max_lens <= RESPONSE + 1);
        assert!(stats.max_hold <= 5);
        assert!(usize::from(stats.waits[LIVE - 1]) <= backlog);
    }
    passed()
}

/// Sends a script and waits for every response.
fn upload(traffic: &Traffic, usb: &mut impl FnMut(), script: Script) {
    let replies = traffic.replies.get();
    traffic::load(script);
    for _ in 0..40 * script.requests() {
        usb();
        if traffic::finished(traffic.replies.get()) {
            break;
        }
    }
    assert!(traffic::finished(traffic.replies.get()));
    assert_eq!(traffic.replies.get() - replies, script.replies());
    assert!(traffic.input.get().is_empty());
}

fn key(index: usize, lens: bool, service: &mut impl FnMut()) {
    let i = index % 2;
    let bits = u8::from(index & 2 == 0) | (u8::from(lens) << 1);
    input(i, bits, service);
}

fn input(i: usize, bits: u8, service: &mut impl FnMut()) {
    rows(i, &[bits, 0, 0, 0, 0], service);
}

fn rows(i: usize, keys: &[u8; 5], service: &mut impl FnMut()) {
    let frame = frames::frame(i as u8 + 1, HAS_KEYS, keys, 1);
    sustained::transfer(i, POLL);
    service();
    sustained::transfer(i, &[2, 1]);
    check(BASE[i], 0x80);
    sustained::transfer(i, POLL);
    service();
    check(BASE[i], 0x80);
    sustained::transfer(i, &frame[..2 + SLOT_SIZE]);
    service();
    check(BASE[i], 0x80);
    sustained::transfer(i, POLL);
    service();
}

#[inline(never)]
fn measure_queue(
    traffic: &Traffic,
    service: &mut impl FnMut(),
    usb: &mut impl FnMut(),
    load: Workload,
    stats: &mut Stats,
) {
    let Workload {
        backlog,
        interval,
        lens_interval,
        binding,
    } = load;
    let layer = matches!(binding, Binding::Layer);
    let keys = match binding {
        Binding::Keypad => [Key::KpDecimal, Key::KpHexadecimal],
        _ => [Key::Esc, Key::Backspace],
    };
    let reports = traffic.keyboard_reports.get();
    traffic.blocked.set(true);
    for index in 0..backlog {
        put(RTC, ((index + 2) * 32768).div_ceil(1000) as u32);
        key(index, false, service);
        usb();
    }
    assert_eq!(traffic.keyboard_reports.get(), reports);
    assert!(backlog == 0 || traffic.blocked_polls.get() > 0);
    traffic.blocked.set(false);
    let mut next = 0;
    let mut start = 0;
    let mut output = 0;
    let mut replies = 0;
    let mut reading = false;
    for turn in 0..LIVE * interval + backlog + 100 {
        put(RTC, ((backlog + turn + 2) * 32768).div_ceil(1000) as u32);
        if !reading && next < LIVE {
            traffic::load(Script::colors());
            output = traffic.output_len.get();
            replies = traffic.replies.get();
            start = turn;
            reading = true;
        }
        if next < LIVE && turn.is_multiple_of(interval) {
            key(next, next.is_multiple_of(lens_interval), service);
            next += 1;
        } else {
            service();
        }
        let before = traffic.keyboard_reports.get();
        let bytes = traffic.output_len.get();
        usb();
        traffic::check(traffic.output_len.get() - bytes);
        if traffic.keyboard_reports.get() != before {
            assert_eq!(traffic.keyboard_reports.get(), before + 1);
            let mut expected = [0; 30];
            expected[0] = 1;
            for (side, key) in keys.into_iter().enumerate() {
                if matches!((stats.keys + 4 - side) % 4, 0 | 1) {
                    let code = key as usize;
                    expected[2 + code / 8] |= 1 << (code % 8);
                }
            }
            assert_eq!(traffic.keyboard.get(), expected);
            if stats.keys < backlog {
                assert_eq!(turn, stats.keys);
            } else {
                let wait = turn.checked_sub((stats.keys - backlog) * interval).unwrap();
                stats.waits.push(wait.try_into().unwrap()).unwrap();
                stats.total_key += wait;
            }
            stats.keys += 1;
        }
        if let Some(event) = traffic::take_event(&traffic.event) {
            let value = if !stats.lens.is_multiple_of(2) {
                0
            } else if layer {
                1
            } else {
                2
            };
            assert_eq!(
                event,
                if layer {
                    Event::Layer(value)
                } else {
                    Event::Lens { kind: 4, value }
                }
            );
            let issued = (stats.lens / 2 * lens_interval + stats.lens % 2 * 2) * interval;
            let wait = turn.checked_sub(issued).unwrap();
            if stats.lens.is_multiple_of(2) {
                stats.last_hold = turn;
            } else {
                stats.max_hold = stats.max_hold.max(turn - stats.last_hold);
            }
            stats.total_lens += wait;
            stats.max_lens = stats.max_lens.max(wait);
            stats.lens += 1;
        }
        if stats.keys == backlog + next {
            stats.caught_up.get_or_insert(turn);
        }
        if reading && traffic::finished(traffic.replies.get()) {
            assert_eq!(traffic.output_len.get() - output, TABLE);
            assert_eq!(traffic.replies.get() - replies, TABLE / 64);
            assert!(traffic.input.get().is_empty());
            stats.tables += 1;
            stats.max_config = stats.max_config.max(turn - start + 1);
            reading = false;
        }
        if next == LIVE
            && !reading
            && stats.keys == backlog + LIVE
            && stats.lens == LIVE / lens_interval * 2
        {
            break;
        }
    }
    assert_eq!(stats.keys, backlog + LIVE);
    assert_eq!(stats.lens, LIVE / lens_interval * 2);
    assert!(!reading && stats.tables > 0);
    assert!(!traffic.keys_down.get());
    assert_eq!(stats.waits.len(), LIVE);
    assert_eq!(traffic.keyboard_reports.get() - reports, backlog + LIVE);
    assert!(stats.max_config >= TABLE / 64);
}
