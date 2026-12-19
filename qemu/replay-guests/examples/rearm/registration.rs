use super::*;
#[cfg(feature = "spi-diagnostics")]
#[path = "registration/observed.rs"]
mod observed;
use burst::profile::print;
use core::{
    pin::pin,
    task::{Context, Waker},
};
use dygma_protocol::Packet;

const HALF: usize = 0x180000;
const GPIO: usize = 0x20000000;

fn patch(at: usize, value: u16) {
    unsafe { write_volatile(at as *mut u16, value) };
}

fn sync() {
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

fn init_half() {
    for (addr, ret) in [
        (0x3794, 1),
        (0x16d0, 0),
        (0x31b8, 0),
        (0x31fc, 0),
        (0x1820, 0),
        (0x33d4, 0),
        (0x3678, 0),
    ] {
        patch(HALF + addr, 0x2000 + ret);
        patch(HALF + addr + 2, 0x4770);
    }
    // Mock read: copy the supplied SPI header to the half's buffer.
    for (i, op) in [0x8008, 0x2000, 0x4770].into_iter().enumerate() {
        patch(HALF + 0x32ec + i * 2, op);
    }
    let table = HALF + 0x15b24;
    assert_eq!(get(table), 0x100369e8);
    put(table, get(table) - 0x10005000 + HALF as u32);
    for (offset, val) in [(0x16204, 1), (0x16208, 1), (0x1620c, 0)] {
        let at = get(HALF + offset) as usize;
        assert!((0x2000b600..0x2000b700).contains(&at));
        unsafe { write_volatile(at as *mut u8, val) };
    }
    sync();
}

fn half_frame(id: u8, cmd: u8) -> [u8; 34] {
    let send: extern "C" fn(*mut u8) -> u32 = unsafe { transmute(HALF + 0x161a1) };
    let mut frame = [0; 34];
    frame[..3].copy_from_slice(&[34, 3, cmd]);
    let device = id;
    put(0x20002e60, core::ptr::addr_of!(device) as u32);
    assert_eq!(send(frame[2..].as_mut_ptr()), 1);
    assert_eq!(&frame[..], &frames::frame(id, cmd, &[], 1)[..34]);
    frame
}

fn presence(status: u8) -> bool {
    probe_half(&mut [0; 20], status)
}

fn probe_half(state: &mut [u32; 20], status: u8) -> bool {
    state[1] = u16::from_le_bytes([2, status]) as u32;
    state[13] = 1000;
    let probe: extern "C" fn(*mut u32) = unsafe { transmute(HALF + 0x122f9) };
    probe(state.as_mut_ptr());
    assert!(matches!(state[0], 13 | 0x101));
    state[0] == 0x101
}

fn stock_rtc() {
    let instance = get(0x3af1c) as usize;
    let initial = get(0x4c950) as usize + (instance - get(0x4c954) as usize);
    assert_eq!(initial, 0x523f8);
    assert_eq!(get(initial), 0x40011000);
    put(instance, 0x20004000);
    put(instance + 4, get(initial + 4));
    put(0x20004508, 45);
    // Stub the queue setup and return after the driver writes PRESCALER.
    patch(0x390ea, 0x2000);
    patch(0x390ec, 0x4770);
    patch(0x3b214, 0x2000);
    patch(0x3b216, 0xbd38);
    patch(0x3aeec, 0xb002);
    patch(0x3aeee, 0xbd10);
    sync();
    let timer: extern "C" fn() -> u32 = unsafe { transmute(0x3aec5usize) };
    assert_eq!(timer(), 0);
    assert_eq!(get(0x20004508), 0);
}

fn stock() {
    stock_rtc();
    for addr in [0x3e77a, 0x43b40, 0x3bcd6] {
        patch(addr, 0x2320);
        patch(addr + 2, 0x061b);
    }
    patch(0x3bce0, 0x4770);
    patch(0x3e7a2, 0x4770);
    patch(0x443d2, 0xbd08);
    sync();
    let reset: extern "C" fn() = unsafe { transmute(0x3e77busize) };
    let release: extern "C" fn() = unsafe { transmute(0x443c5usize) };
    let pins: extern "C" fn() = unsafe { transmute(0x40bcdusize) };
    let select_rc: extern "C" fn() = unsafe { transmute(0x3bcd7usize) };
    put(GPIO + 0x518, 1);
    select_rc();
    assert_eq!(get(GPIO + 0x518), 0);
    reset();
    assert_eq!([get(GPIO + 0x770), get(GPIO + 0x774)], [3, 3]);
    assert_eq!(get(GPIO + 0x50c), 1 << 29);
    pins();
    for (at, expected) in [(0x2000ce5c, [0, 20, 17, 3]), (0x2000e60c, [41, 11, 1, 2])] {
        assert_eq!([12, 16, 20, 24].map(|offset| get(at + offset)), expected);
        assert_eq!(get(at + 28) & 255, 1);
    }
    put(0x200099f0, 0x20011000);
    for (i, base) in BASE.into_iter().enumerate() {
        stock_init(i);
        check(base, 0x82);
    }
    release();
    assert_eq!([get(GPIO + 0x770), get(GPIO + 0x774)], [0, 0]);
}

fn stock_registration() {
    let pair = |data: [&[u8]; 2]| {
        for (i, bytes) in data.into_iter().enumerate() {
            handoff::receive(i, bytes, false);
            put(BASE[i] + 0x54c, 2);
            put(BASE[i] + ACQUIRED, 0);
        }
        put(PEND, MASK[0] | MASK[1]);
    };
    for _ in 0..2 {
        pair([&[255; 2]; 2]);
        for base in BASE {
            check(base, 0x82);
        }
    }
    pair([&[2, 1]; 2]);
    for base in BASE {
        check(base, 0x80);
    }
    pair([&[255; 2]; 2]);
    for base in BASE {
        check(base, 0x80);
    }
    let frames = [half_frame(1, 1), half_frame(2, 1)];
    pair([&frames[0], &frames[1]]);
    for (i, base) in BASE.into_iter().enumerate() {
        check(base, 0x80);
        let link = 0x20010000 + i * 0x100;
        assert_eq!(get(link + 0x80 + 0x24) & 0xff00, 0x100);
        assert_eq!(get(get(link + 16) as usize + 8) >> 16, 32);
    }
}

fn status(i: usize) -> u8 {
    let base = BASE[i];
    if get(base + RELEASE) == 0 {
        return 255;
    }
    unsafe { read_volatile((get(base + 0x544) + 1) as *const u8) }
}

pub(super) fn run(config: u32) -> ! {
    let case = config & !0x4000;
    init_half();
    for byte in 0..=255 {
        assert_eq!(presence(byte), !matches!(byte, 0 | 255));
    }
    if case == 0 {
        startup::controls();
        stock();
        for i in 0..2 {
            assert!(presence(status(i)));
        }
        stock_registration();
    } else {
        rust(case >> 2);
    }
    print(format_args!("registration {case} passed"));
    passed()
}

const P0: usize = 0x20100000;
const CS: u32 = (1 << 2) | (1 << 3);
const RESET: u32 = 3 << 28;

fn ready() -> bool {
    get(P0 + 0x510) & CS == CS
        && BASE.into_iter().all(|base| {
            let in_ram =
                |pointer: u32, len: u32| (0x20020000..=0x200a0000 - len).contains(&pointer);
            get(base + RELEASE) == 1
                && get(base + END) == 0
                && get(base + 0x400) == 0
                && get(base + 0x304) & 2 != 0
                && get(base + 0x538) == 130
                && get(base + 0x548) == 2
                && in_ram(get(base + 0x534), 130)
                && in_ram(get(base + 0x544), 2)
                && (get(base + 0x534) + 130 <= get(base + 0x544)
                    || get(base + 0x544) + 2 <= get(base + 0x534))
                && {
                    let tx = get(base + 0x544) as *const u8;
                    unsafe { read_volatile(tx) == 2 && read_volatile(tx.add(1)) == 0x82 }
                }
        })
}

fn rust(scenario: u32) {
    use embassy_nrf::gpio::{Flex, OutputDrive, Pull};
    use startup::Case::*;
    let group = scenario / 16;
    let (force, held) = match group {
        0..=16 => (None, false),
        #[cfg(feature = "spi-diagnostics")]
        26..=30 | 34..=39 => (None, false),
        #[cfg(feature = "spi-diagnostics")]
        31..=33 => (Some(TemporaryRc), false),
        17 => (Some(Cold), true),
        18 => (Some(Rc), true),
        19 | 25 => (Some(Crystal), true),
        20 => (Some(Pending), true),
        21 => (Some(TemporaryRc), true),
        22 => (Some(Crystal), false),
        23 | 24 => (None, true),
        _ => unreachable!(),
    };
    let rc = force.is_some_and(startup::force);
    assert_eq!(rc, force.is_some());
    let crystal_owns_pads = matches!(group, 16 | 19..=23) && !rc;
    let independent_signal_loss = group == 25;
    let p = unsafe { embassy_nrf::Peripherals::steal() };
    let mut reset = [Flex::new(p.P0_28), Flex::new(p.P0_29)];
    let reset_high = scenario & 2 == 0 || matches!(group, 28 | 35..=38);
    let inputs = if reset_high { RESET } else { 0 };
    put(P0 + 0x510, CS | if held { 0 } else { inputs });
    if held {
        for (i, pin) in reset.iter_mut().enumerate() {
            pin.set_low();
            assert_eq!(get(P0 + 0x50c), 1 << (28 + i));
        }
        for pin in &mut reset {
            pin.set_as_output(OutputDrive::Standard);
        }
        assert_eq!([get(P0 + 0x770), get(P0 + 0x774)], [3, 3]);
    } else {
        for pin in &mut reset {
            pin.set_as_input(Pull::None);
        }
    }
    let reset = core::cell::RefCell::new(reset);
    let release = || {
        if !ready() {
            assert_eq!([get(P0 + 0x770), get(P0 + 0x774)], [3, 3]);
            return false;
        }
        for (i, pin) in reset.borrow_mut().iter_mut().enumerate() {
            pin.set_as_input(Pull::None);
            assert_eq!(get(P0 + 0x770 + i * 4), 0);
        }
        true
    };
    let first = (scenario & 1) as usize;
    let delay = if group < 16 {
        [0, 99, 100, 101, 299, 999, 1000, 1001][(group % 8) as usize]
    } else {
        99
    };
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    for (base, pins) in BASE.into_iter().zip([[17, 0, 20, 3], [1, 41, 11, 2]]) {
        assert_eq!([0x508, 0x50c, 0x510, 0x514].map(|o| get(base + o)), pins);
        assert_eq!(get(base + 0x554), 2);
        put(base + 0x400, u32::from(group >= 28));
    }
    let events = Events::new();
    events.set_configured(scenario & 8 != 0);
    let bridge = Bridge::new(&events);
    let known = || {
        let t = events.registration_telemetry();
        [t.left.connected, t.right.connected]
    };
    let time = core::cell::Cell::new(0);
    let mut task = pin!(bridge.run_with_housekeeping(
        one,
        two,
        || time.get(),
        |_, service| {
            bridge.tick_with_service(
                time.get(),
                reset.borrow().each_ref().map(|pin| pin.is_high()),
                service,
            );
        }
    ));
    let mut poll = || {
        assert!(
            task.as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        )
    };
    poll();

    #[cfg(feature = "spi-diagnostics")]
    let trace =
        |i: usize| dygma_split_link::diagnostics::port([Port::One, Port::Two][i]).snapshot();
    #[cfg(feature = "spi-diagnostics")]
    assert_eq!([trace(0)[0], trace(1)[0]], [u16::from(group >= 28); 2]);
    #[cfg(feature = "spi-diagnostics")]
    if group == 39 {
        return observed::diagnose(poll);
    }
    #[cfg(feature = "spi-diagnostics")]
    if matches!(group, 28..=31 | 35..=38) {
        return observed::replay(group, first, &time, poll, known);
    }
    let mut halves = [[0; 20]; 2];
    let early = matches!(group, 8..=16 | 22);
    if early {
        for (i, half) in halves.iter_mut().enumerate() {
            assert!(!probe_half(half, status(i)));
        }
    }
    for i in [first, 1 - first] {
        if group >= 28 {
            check(BASE[i], 0x82);
            continue;
        }
        let base = BASE[i];
        assert_eq!(get(base + ACQUIRE), 1);
        if i != first {
            time.set(if held && scenario & 2 != 0 { 50 } else { 1 });
            if held {
                assert!(!release());
                assert_eq!([get(P0 + 0x770), get(P0 + 0x774)], [3, 3]);
            } else {
                assert!(presence(status(first)));
                assert!(!presence(status(i)));
            }
        }
        put(base + 0x400, 1);
        put(base + ACQUIRED, 1);
        #[cfg(feature = "spi-diagnostics")]
        assert_eq!(trace(i)[0], 0);
        #[cfg(feature = "spi-diagnostics")]
        if group == 27 && i != first {
            time.set(3000);
            poll();
            assert_eq!([trace(first)[0], trace(i)[0]], [2, 0]);
            assert_eq!(known(), [false; 2]);
            return;
        }
        put(PEND, MASK[i]);
        poll();
        check(base, 0x82);
        #[cfg(feature = "spi-diagnostics")]
        assert_eq!(trace(i)[0], 2);
        put(base + 0x400, 0);
    }
    if held {
        assert!(ready());
        for base in BASE {
            let tx = get(base + 0x544) as *mut u8;
            unsafe {
                write_volatile(tx.add(1), 0x80);
            }
            assert!(!release());
            unsafe {
                write_volatile(tx.add(1), 0x82);
            }
            for (offset, bad) in [
                (RELEASE, 0),
                (END, 1),
                (0x400, 1),
                (0x304, 0),
                (0x538, 0),
                (0x548, 0),
                (0x534, 0),
                (0x544, 0),
            ] {
                let original = get(base + offset);
                put(base + offset, bad);
                assert!(!release());
                put(base + offset, original);
            }
        }
        for pin in [2, 3] {
            put(P0 + 0x510, CS & !(1 << pin));
            assert!(!release());
        }
        put(P0 + 0x510, CS);
        assert!(release());
        put(P0 + 0x510, CS | inputs);
    }
    assert!(reset.borrow().iter().all(|r| r.is_high() == reset_high));
    if early {
        time.set(999);
        patch(HALF + 0x3794, 0x2000);
        sync();
        for (i, half) in halves.iter_mut().enumerate() {
            assert!(!probe_half(half, status(i)));
        }
        patch(HALF + 0x3794, 0x2001);
        sync();
        time.set(1000);
    }
    assert_eq!(known(), [false; 2]);
    let start = time.get();
    let receive = |i: usize, data: &[u8]| {
        // Model the END_ACQUIRE shortcut after the first READY release.
        put(BASE[i] + 0x400, 1);
        handoff::receive(i, data, false);
    };
    if crystal_owns_pads || independent_signal_loss {
        for n in 0..=3 {
            time.set(start + n * 1000);
            poll();
            // No MISO response on one socket and no SCK on the other.
            receive(0, &[255; 2]);
            put(PEND, MASK[0]);
            poll();
            for half in &mut halves {
                assert!(!probe_half(half, 255));
            }
            assert_eq!(known(), [false; 2]);
            assert_eq!(bridge.connected(Port::One), None);
            assert_eq!(bridge.connected(Port::Two), None);
        }
        #[cfg(feature = "spi-diagnostics")]
        {
            assert_eq!(trace(0)[1], 4);
            assert_eq!(trace(1)[1], 0);
            assert_eq!([trace(0)[6], trace(1)[6]], [0, 0]);
        }
        return;
    }
    let ids = if scenario & 4 == 0 { [1, 2] } else { [2, 1] };
    let mut pair = |bytes: [&[u8]; 2]| {
        for (i, data) in bytes.into_iter().enumerate() {
            receive(i, data);
        }
        put(PEND, MASK[0] | MASK[1]);
        poll();
        for base in BASE {
            assert_eq!(get(base + RELEASE), 1);
        }
    };
    for (i, half) in halves.iter_mut().enumerate() {
        assert!(probe_half(half, status(i)));
    }
    pair([&[255; 2]; 2]);
    for cmd in [1, 2] {
        if cmd == 2 {
            time.set(start + delay);
            #[cfg(feature = "spi-diagnostics")]
            if group >= 32 {
                time.set(observed::advance(99, if group == 32 { 45 } else { 0 }));
            }
        }
        pair([&[255; 2]; 2]);
        pair([&[2, 1]; 2]);
        for base in BASE {
            check(base, 0x80);
        }
        pair([&[255; 2]; 2]);
        let frames = ids.map(|id| half_frame(id, cmd));
        #[cfg(feature = "spi-diagnostics")]
        if group == 26 {
            let mut broken = frames;
            broken[first][5] ^= 1;
            pair([&broken[0], &broken[1]]);
            assert_eq!([trace(first)[5], trace(first)[6]], [1, 0]);
            assert_eq!(trace(1 - first)[6], u16::from(ids[1 - first]));
            handoff::receive(first, &[255; 2], true);
            put(PEND, MASK[first]);
            poll();
            assert_eq!([trace(first)[3], trace(first)[4]], [u16::MAX, 1]);
            return;
        }
        pair([&frames[0], &frames[1]]);
        assert_eq!(known(), [true; 2]);
        for base in BASE {
            check(base, 0x80);
        }
        pair([&[255; 2]; 2]);
        if cmd == 2 && delay >= 1000 {
            for port in [Port::One, Port::Two] {
                assert_eq!(bridge.connected(port), None);
            }
        }
        for base in BASE {
            check(base, 0x85);
        }
        pair([&[2, 2]; 2]);
        for base in BASE {
            let tx = get(base + 0x544) as *const u8;
            assert_eq!(get(base + 0x548), 34);
            let packet = Packet::from_spi_slot(unsafe { &*tx.add(2).cast() }).unwrap();
            let expected = if cmd == 2 && delay >= 1000 { 1 } else { cmd };
            assert_eq!((packet.command, packet.device), (expected, 5));
        }
        pair([&[255; 34]; 2]);
    }
    for port in [Port::One, Port::Two] {
        assert_eq!(bridge.connected(port).is_some(), delay < 1000);
    }
    bridge.tick(time.get() + 999, [reset_high; 2]);
    assert_eq!(known(), [true; 2]);
    bridge.tick(time.get() + 1000, [reset_high; 2]);
    assert_eq!(known(), [false; 2]);
    #[cfg(feature = "spi-diagnostics")]
    for (i, id) in ids.into_iter().enumerate() {
        let values = trace(i);
        assert_eq!(
            &values[..8],
            &[
                if group >= 28 { 1 } else { 2 },
                15,
                2,
                34,
                0,
                0,
                id.into(),
                u16::from(delay < 1000)
            ]
        );
        assert!(values[8] >= 1);
    }
}
