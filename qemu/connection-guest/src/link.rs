use super::{
    IO,
    connection::link::{Backend, Handshake, Link, Signals, State},
    fail, get, print, put, redirect, word,
};
const SIDE: usize = IO + 3072;
const COM: usize = SIDE + 0x58;
const SPI: usize = SIDE + 128;
const RF: usize = SPI + 64;
const TIMER: usize = 0x2000b018;
const INPUT: usize = RF + 8;
const FAULT: usize = INPUT + 1;
const SPACE: usize = INPUT + 2;
const READ: usize = INPUT + 3;
const SENT: usize = INPUT + 4;
const CALLBACK: usize = INPUT + 5;
const DETACH: usize = INPUT + 6;

extern "C" fn send(_: usize, packet: usize) -> u32 {
    put(SENT, get(packet));
    get(SPACE) as u32
}
extern "C" fn read(_: usize, packet: usize) -> u32 {
    put(READ, 1);
    if get(INPUT) == 255 {
        return 0;
    }
    if get(FAULT) != 0 {
        put(COM + 6, 1);
        return 0;
    }
    put(packet, get(INPUT));
    1
}
extern "C" fn callback(_: usize, command: usize, _: usize) {
    put(CALLBACK, get(command))
}
extern "C" fn detach() {
    put(DETACH, 1)
}
fn pointer(at: usize) -> usize {
    unsafe { core::ptr::read_volatile(at as *const usize) }
}
fn compare(link: &mut Link, now: u64, s: Signals) {
    let step: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4c08fusize) };
    word(TIMER, now as u32);
    word(TIMER + 4, (now >> 32) as u32);
    word(SPI, (SPI + 8) as u32);
    put(SPI + 8 + 0x24, s.spi as u8);
    if s.spi {
        word(SIDE + 4, SPI as u32);
    }
    put(RF + 1, s.rf as u8);
    put(INPUT, s.command.unwrap_or(255));
    put(FAULT, s.wrong_device as u8);
    put(SPACE, s.can_send as u8);
    put(READ, 0);
    put(SENT, 255);
    put(CALLBACK, 255);
    put(DETACH, 0);
    let registered = pointer(SIDE + 4) != 0;
    step(SIDE);
    let e = link.step(now, s);
    if get(SENT) != e.send.unwrap_or(255)
        || get(READ) != e.read as u8
        || get(CALLBACK) != e.callback.unwrap_or(255)
        || get(DETACH) != e.detach as u8
    {
        fail(b"link effects\0")
    }
    let phase = match link.handshake {
        Handshake::Idle => 1,
        Handshake::Probe => 2,
        Handshake::Wait(deadline) => {
            if unsafe { core::ptr::read_volatile((COM + 8) as *const u64) } != deadline {
                fail(b"link deadline\0")
            }
            3
        }
        Handshake::Ready => 4,
        Handshake::Disconnect => 5,
    };
    let mode = match link.mode {
        None => 1,
        Some(Backend::Wired) => 2,
        Some(Backend::Rf) => 3,
        Some(Backend::BleRelay) => 4,
    };
    let state = match link.state {
        State::Detached => 1,
        State::Connecting => 2,
        State::Connected => 3,
        State::Disconnecting => 4,
    };
    if get(COM + 4) != phase || get(SIDE + 0x68) != state || get(SIDE + 0x69) != mode {
        fail(b"link state\0")
    }
    if get(COM + 5) != link.disconnect as u8
        || get(COM + 6) != link.mismatch as u8
        || get(SIDE + 0x6d) != link.reconnect as u8
        || (pointer(SIDE + 4) != 0) != (registered && !e.unregister_spi)
    {
        fail(b"link flags\0")
    }
}

pub fn exercise() {
    for (at, f) in [
        (0x4b064, send as *const ()),
        (0x4b072, read as *const ()),
        (0x4b192, callback as *const ()),
        (0x4b08e, detach as *const ()),
    ] {
        redirect(at, f);
    }
    unsafe { core::arch::asm!("dsb", "isb") };
    let init: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x4bf55usize) };
    let enable_rf: extern "C" fn(usize, usize) = unsafe { core::mem::transmute(0x4bfb5usize) };
    let enable_ble: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4bfa5usize) };
    for side in [1, 2] {
        for scenario in 0..1024u32 {
            init(SIDE, side);
            let mut link = Link::default();
            let mut now = 0xffff_0000u64;
            let mut rng = scenario + 1;
            for turn in 0..64 {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                if turn == 0 || turn == 32 {
                    match (rng >> 16) % 3 {
                        0 => {
                            enable_rf(SIDE, RF);
                            link.enable(Backend::Rf);
                        }
                        1 => {
                            enable_ble(SIDE);
                            link.enable(Backend::BleRelay);
                        }
                        _ => (),
                    }
                }
                now += [1, 99999, 100000, 100001, 50, 100, 0, 0][(rng >> 29) as usize];
                let s = Signals {
                    spi: rng & 0x700 != 0x700 && (turn >= 24 || scenario % 2 == 0),
                    rf: rng & 0x7000 != 0x7000,
                    can_send: rng & 0x30000 != 0,
                    wrong_device: rng & 0x380000 == 0,
                    command: [
                        None,
                        Some(2),
                        Some(1),
                        Some(10),
                        Some(2),
                        Some(3),
                        Some(2),
                        Some(51),
                    ][((rng >> 22) & 7) as usize],
                };
                compare(&mut link, now, s);
            }
        }
    }
    wired_startup();
    restart_loss();
    print(b"link passed 131072 paired handshake and transport turns\n\0")
}

fn restart_loss() {
    use super::hands;
    use dygma_protocol::Side;
    redirect(0x492a4, super::ignore as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    let init: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x4bf55usize) };
    let enable_rf: extern "C" fn(usize, usize) = unsafe { core::mem::transmute(0x4bfb5usize) };
    for (id, side) in [(1, Side::Left), (2, Side::Right)] {
        for cut in 7..=10 {
            init(SIDE, id);
            enable_rf(SIDE, RF);
            let mut link = Link::default();
            link.enable(Backend::Rf);
            let mut state = hands::reset();
            for turn in 0..=12 {
                let command = match turn {
                    5 | 9 => Some(2),
                    6 => Some(10),
                    7 => Some(1),
                    _ => None,
                };
                compare(
                    &mut link,
                    turn,
                    Signals {
                        rf: turn < cut,
                        can_send: true,
                        command,
                        ..Signals::default()
                    },
                );
                let callback = get(CALLBACK);
                if callback != 255 {
                    hands::event(&mut state, id as u8 + 2, callback, false);
                }
                if turn == 6 && state.rows(side) == [0; 5] {
                    fail(b"missing held keys\0")
                }
            }
            let stale = matches!(cut, 8 | 9);
            if link.state != State::Detached
                || (state.rows(side) != [0; 5]) != stale
                || state.preferred(side).is_some() != stale
            {
                fail(b"RF restart release\0")
            }
        }
    }
    print(b"link found 4 stale holds in 8 RF restart cuts\n\0")
}

fn wired_startup() {
    let init: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x4bf55usize) };
    for id in [1, 2] {
        for delay in [
            0, 99_000, 99_999, 100_000, 100_001, 101_000, 299_000, 999_000,
        ] {
            init(SIDE, id);
            let mut link = Link::default();
            let wired = |command| Signals {
                spi: true,
                can_send: true,
                command,
                ..Signals::default()
            };
            compare(&mut link, 0, wired(None));
            compare(&mut link, 1, wired(None));
            assert_eq!(get(SENT), 1);
            compare(&mut link, 1 + delay, wired(Some(2)));
            if delay >= 100_000 {
                assert_eq!(get(READ), 0);
                assert!(link.handshake == Handshake::Probe);
                compare(&mut link, 2 + delay, wired(Some(2)));
                assert_eq!(get(SENT), 1);
                compare(&mut link, 3 + delay, wired(Some(2)));
            }
            assert_eq!(get(SENT), 2);
            assert_eq!(get(CALLBACK), 2);
            assert!(link.state == State::Connected);
        }
    }
    print(b"wired startup matched 16 stock CONNECTED schedules\n\0");
}
