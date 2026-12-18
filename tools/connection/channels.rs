use super::{
    ACTION, IO,
    connection::channel::{
        Operation::{self, *},
        Selection, select,
    },
    fail, get,
    peers::{MANAGER, RECORDS},
    print, put,
    radio::IMAGE,
    redirect,
};
use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

const TRACE: usize = IO + 512;
const LENGTH: usize = IO + 480;
const EXIT: usize = LENGTH + 1;
const CHANNEL: usize = MANAGER + 0x142;

fn event(op: Operation) {
    let i = get(LENGTH);
    if i >= 20 {
        fail(b"too many channel operations\0")
    }
    unsafe { core::ptr::write_volatile((TRACE as *mut Operation).add(i as usize), op) };
    put(LENGTH, i + 1);
}

extern "C" fn wait(ms: u32) {
    if ms != 200 {
        fail(b"delay length\0")
    }
    event(Wait(ms as u16));
}
extern "C" fn show(_: usize, id: u32) {
    event(ShowChannel(id as u8))
}
extern "C" fn clear(_: usize, id: u32) {
    if id != 5 {
        fail(b"channel clear\0")
    }
    event(ClearConnection)
}
extern "C" fn record<const N: u8>() {
    event(match N {
        0 => RefreshLighting,
        1 => UpdateName,
        2 => StopAdvertising,
        3 => Commit(get(IMAGE + 1893)),
        4 => Flush,
        5 => UpdateAddress,
        6 => Disconnect,
        7 => ConfigureGap,
        8 => ConfigureAdvertising,
        9 => Advertise { filtered: false },
        10 => Advertise { filtered: true },
        _ => fail(b"unknown operation\0"),
    })
}
extern "C" fn exit_layer() {
    put(EXIT, 1)
}

fn install() {
    for (at, callback) in [
        (0x402fc, clear as *const ()),
        (0x40308, show as *const ()),
        (0x4293c, record::<0> as *const ()),
        (0x4230c, record::<1> as *const ()),
        (0x31ec4, record::<2> as *const ()),
        (0x2e720, wait as *const ()),
        (0x3f640, record::<3> as *const ()),
        (0x3f700, record::<4> as *const ()),
        (0x31f4c, record::<5> as *const ()),
        (0x32160, record::<6> as *const ()),
        (0x31d04, record::<7> as *const ()),
        (0x31d68, record::<8> as *const ()),
        (0x31e4c, record::<9> as *const ()),
        (0x31ef4, record::<10> as *const ()),
        (0x4275c, exit_layer as *const ()),
    ] {
        redirect(at, callback)
    }
    unsafe { core::arch::asm!("dsb", "isb") };
}

fn compare(current: u8, position: u8, state: u8, advertising: bool, occupied: bool) -> bool {
    let handler: extern "C" fn(usize, *mut u16, u32, u32) -> u32 =
        unsafe { core::mem::transmute(0x42c75usize) };
    put(LENGTH, 0);
    put(EXIT, 0);
    put(ACTION, 0);
    put(IO + 4, 1);
    put(IO + 8, advertising as u8);
    put(MANAGER + 0x14a, 1);
    put(MANAGER + 0x14b, 0);
    put(CHANNEL, current);
    put(IMAGE + 1893, current);
    for i in 0..5 {
        put(RECORDS + 40 * i, if occupied { i as u8 } else { 255 });
        put(RECORDS + 40 * i + 1, if occupied { 0 } else { 255 });
    }
    let mut key = 4u16;
    let result = handler(MANAGER, &mut key, position.into(), state.into());
    let selection = select(position, state, current, advertising);
    let changed = matches!(selection, Selection::Switch(_));
    if result != u32::from(changed)
        || get(EXIT) != u8::from(selection == Selection::Exit)
        || get(ACTION) != 3 * u8::from(selection == Selection::Reset)
    {
        fail(b"channel decision\0")
    }
    let channel = if let Selection::Switch(id) = selection {
        id
    } else {
        current
    };
    if get(CHANNEL) != channel || get(IMAGE + 1893) != channel {
        fail(b"channel persistence\0")
    }
    let mut index = 0;
    {
        let mut future = pin!(selection.run([occupied; 5], async |op| {
            if index >= get(LENGTH)
                || unsafe {
                    core::ptr::read_volatile((TRACE as *const Operation).add(index as usize))
                } != op
            {
                fail(b"channel sequence\0")
            }
            index += 1;
            Ok::<(), ()>(())
        }));
        if future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            != Poll::Ready(Ok(()))
        {
            fail(b"channel poll\0")
        }
    }
    if index != get(LENGTH) {
        fail(b"channel trace length\0")
    }
    changed
}

pub fn exercise() {
    install();
    let mut switches = 0;
    for current in 0..5 {
        for position in 0..16 {
            for state in 0..4 {
                for advertising in [false, true] {
                    for occupied in [false, true] {
                        switches +=
                            u32::from(compare(current, position, state, advertising, occupied));
                    }
                }
            }
        }
    }
    if switches != 160 {
        fail(b"channel count\0")
    }
    delayed_metadata();
    holds();
    print(b"channels passed 1280 top row cases and 160 switches\n\0")
}

fn delayed_metadata() {
    const CLOCK: usize = 0x20011eb0;
    let connection: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x42525usize) };
    let name: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x426c1usize) };
    let tick = |now| {
        super::word(CLOCK, now);
        connection(MANAGER, 2000);
        name(MANAGER, 2000);
    };
    let mut cases = 0;
    let mut stale = 0;
    let mut mixed = 0;
    for current in 0..5u8 {
        for next in 0..5u8 {
            if current == next {
                continue;
            }
            for flags in 1..=3u8 {
                for refresh in 0..8u8 {
                    for i in 0..5 {
                        for byte in 0..40 {
                            let value = match byte {
                                0 => i as u8,
                                1 => 0,
                                _ => i as u8 + 1,
                            };
                            put(RECORDS + 40 * i + byte, value);
                            put(IMAGE + 1661 + 40 * i + byte, value);
                        }
                    }
                    put(CHANNEL, current);
                    put(IMAGE + 1893, current);
                    put(MANAGER + 338, flags & 1);
                    put(MANAGER, flags >> 1);
                    put(MANAGER + 339, 0);
                    put(MANAGER + 344, 0);
                    let inputs = |peer: u8, address: u8, label: u8| {
                        put(0x2000adec, peer);
                        put(0x2000aded, 0);
                        for i in 0..6 {
                            put(0x2000a935 + i, address + 1);
                        }
                        for i in 0..32 {
                            put(0x2000a93b + i, label + 1);
                        }
                    };
                    inputs(current, current, current);
                    tick(0);
                    assert!(compare(current, next + 1, 1, false, true));
                    let peer = if refresh & 1 == 0 { current } else { next };
                    let address = if refresh & 2 == 0 { current } else { next };
                    let label = if refresh & 4 == 0 { current } else { next };
                    inputs(peer, address, label);
                    put(LENGTH, 0);
                    tick(2000);
                    assert_eq!(get(LENGTH), 0);
                    tick(2001);
                    let (expected, commits) =
                        super::peers::delayed(current, next, flags, peer, address, label);
                    assert_eq!(get(LENGTH), commits);
                    for (at, value) in expected.into_iter().enumerate() {
                        assert_eq!(get(RECORDS + at), value);
                        assert_eq!(get(IMAGE + 1661 + at), value);
                    }
                    stale += usize::from(commits != 0);
                    mixed += usize::from(flags & 1 != 0 && peer != address);
                    cases += 1;
                }
            }
        }
    }
    assert_eq!((cases, stale, mixed), (480, 340, 160));
    print(b"channels matched 480 delayed metadata switches\n\0");
}

const REQUEST: usize = EXIT + 1;
extern "C" fn note_request(_: usize, channel: u32) {
    if get(REQUEST) != 255 || channel >= 5 {
        fail(b"invalid hold request\0")
    }
    put(REQUEST, channel as u8)
}

fn holds() {
    use super::connection::channel::StockHolds;
    redirect(0x42afc, note_request as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    let handler: extern "C" fn(usize, *mut u16, u32, u32) -> u32 =
        unsafe { core::mem::transmute(0x42c75usize) };
    let mut cases = 0;
    let mut early = 0;
    for first in 0..16 {
        for second in 0..16 {
            for start in [0u32, 5000, u32::MAX - 1000] {
                let mut model = StockHolds::default();
                for i in 1..=5 {
                    super::word(MANAGER + 16 * i, 0);
                    super::word(MANAGER + 16 * i + 4, 0);
                }
                for (col, state, delta) in [
                    (first, 2, 0),
                    (first, 3, 1000),
                    (first, 3, 1001),
                    (second, 2, 1500),
                    (first, 3, 2999),
                    (first, 3, 3000),
                    (first, 1, 3001),
                    (second, 3, 4499),
                    (second, 3, 4500),
                    (second, 1, 4501),
                    (first, 0, 4502),
                    (first, 3, 4503),
                ] {
                    let now = start.wrapping_add(delta);
                    super::word(super::NOW, now);
                    put(REQUEST, 255);
                    let address = 16 + col;
                    let mut key = 4;
                    let result = handler(MANAGER, &mut key, address.into(), state);
                    let expected = model.request(address, state as u8, now);
                    if get(REQUEST) != expected.unwrap_or(255)
                        || result != u32::from(expected.is_some())
                    {
                        fail(b"hold decision\0")
                    }
                    for (i, time) in model.started.iter().enumerate() {
                        let at = MANAGER + 16 * (i + 1);
                        if unsafe { core::ptr::read_volatile(at as *const u64) } != u64::from(*time)
                        {
                            fail(b"hold timestamp\0")
                        }
                    }
                    if delta == 1001 && get(REQUEST) != 255 {
                        early += 1;
                    }
                    cases += 1;
                }
            }
        }
    }
    if cases != 9216 || early != 160 {
        fail(b"hold count\0")
    }
    print(b"channels verified 9216 hold events including 160 early rollover requests\n\0")
}
