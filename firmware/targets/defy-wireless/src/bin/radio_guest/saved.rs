use super::*;
use dygma_neuron_wireless::ble_host::{
    bonds::{Bonds, simulated::Flash},
    pairing::bonded::{MAX_ATTRIBUTES, Peer},
};
use embassy_futures::block_on;
use s140::peer::saved::{Completed, run as radio};

pub(super) const ADDRESS: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
const LIVE_SAVE: bool = cfg!(all(feature = "ble-config", feature = "first-save"));
const ATTRIBUTES: [u8; 9] = [7; 9];
static RESUME: AtomicU32 = AtomicU32::new(0);
static FILTER: AtomicU32 = AtomicU32::new(0);
static SUBSCRIPTIONS: AtomicU32 = AtomicU32::new(0);
static DISABLED: AtomicU32 = AtomicU32::new(0);

pub(super) fn resumed() -> bool {
    RESUME.load(Ordering::Relaxed) == 1
}

pub(super) fn parameters() -> [u8; 5] {
    if scenario() >= 18 {
        [0x35, 16, 16, 1, 2]
    } else {
        [0x34, 16, 16, 0, 0]
    }
}

fn key() -> [u8; 17] {
    let mut value = [3; 17];
    value[16] = 0x41;
    value
}

fn identity() -> [u8; 23] {
    let mut value = [if scenario() == 31 { 0 } else { 9 }; 23];
    value[16..].copy_from_slice(&ADDRESS);
    value
}

pub(super) fn distribute_keys(d: u32) {
    assert!(!resumed());
    assert_eq!(read(d) % 4, 0);
    assert_eq!(read(d + 20) % 4, 0);
    write(read(d), key());
    if !matches!(scenario(), 29 | 31) {
        write(read(d + 20), identity());
    }
}

pub(super) fn cancelling() -> bool {
    scenario() == 32 || (scenario() == 33 && resumed())
}

struct IdleDock;

impl dygma_neuron_wireless::bridge::Socket for IdleDock {
    async fn exchange(&mut self, _: &[u8], _: &mut [u8]) -> Option<usize> {
        core::future::pending().await
    }
}

static WRITTEN: AtomicU32 = AtomicU32::new(0);
static FLASHED: AtomicU32 = AtomicU32::new(0);

pub(super) fn flash_done() -> bool {
    WRITTEN.swap(0, Ordering::Relaxed) == 1
}

fn mapped() -> &'static mut [u8] {
    let pages = dygma_device::defy::memory::BONDS;
    unsafe {
        core::slice::from_raw_parts_mut(pages.start as *mut u8, (pages.end - pages.start) as usize)
    }
}

fn attempt(store: &mut Bonds) -> Result<Completed, Failure> {
    let occupied = store.occupied();
    let p = unsafe { Peripherals::steal() };
    let core = unsafe { cortex_m::Peripherals::steal() };
    let mut events = Events::new();
    let keypad = if scenario() == 52 {
        events.enable_bluetooth_controls();
        Keypad::direct(true)
    } else if cancelling() {
        Keypad::mapped()
    } else {
        Keypad::default()
    };
    let endpoint = Endpoint::new(&mut events);
    let input = endpoint.events();
    let bridge = Bridge::pairing(input, &keypad);
    bridge.tick(0, [true; 2]);
    connect(&bridge, One);
    connect(&bridge, Two);
    use dygma_neuron_wireless::connection::channel::Choice;
    let slot = (scenario() % 5) as u8;
    keypad.start(occupied, store.selected(), 0);
    let mut menu = pin!(keypad.choose(occupied));
    bridge.tick(0, [true; 2]);
    if keypad.is_direct() {
        if !resumed() {
            assert!(poll_once(menu.as_mut()).is_pending());
            send(&bridge, One, HAS_KEYS, &[0, 0, 0, 0, 8]);
            send(&bridge, One, HAS_KEYS, &[0; 5]);
            send(&bridge, Two, HAS_KEYS, &[1 << (slot + 1), 0, 0, 0, 0]);
            send(&bridge, Two, HAS_KEYS, &[0; 5]);
            bridge.tick(1, [true; 2]);
        }
    } else {
        assert!(poll_once(menu.as_mut()).is_pending());
        let (port, key) = if resumed() {
            (One, 5 - slot)
        } else {
            (Two, slot + 1)
        };
        send(&bridge, port, HAS_KEYS, &[1 << key, 0, 0, 0, 0]);
        assert!(poll_once(menu.as_mut()).is_pending());
        send(&bridge, port, HAS_KEYS, &[0; 5]);
    }
    assert_eq!(
        poll_once(menu.as_mut()),
        Poll::Ready(if resumed() {
            Choice::Reconnect(slot)
        } else {
            Choice::Pair(slot)
        })
    );
    let mut task = pin!(radio(
        s140::resources!(p),
        &core.NVIC,
        endpoint,
        &keypad,
        store,
        slot
    ));
    if let Poll::Ready(result) = poll_once(task.as_mut()) {
        return result.map(|r| r.0.unwrap());
    }
    bridge.tick(1, [true; 2]);
    if cancelling() {
        assert_eq!(PHASE.load(Ordering::Relaxed), 0);
        send(&bridge, Two, HAS_KEYS, &[1, 0, 0, 0, 0]);
        let Poll::Ready(Ok((None, _))) = poll_once(task.as_mut()) else {
            panic!()
        };
        assert_eq!(DISABLED.load(Ordering::Relaxed), 2);
        assert_eq!(occupied[slot as usize], resumed());
        let mut again = pin!(keypad.choose(occupied));
        assert!(poll_once(again.as_mut()).is_pending());
        bridge.tick(2, [true; 2]);
        assert!(poll_once(again.as_mut()).is_pending());
        send(&bridge, Two, HAS_KEYS, &[0; 5]);
        send(&bridge, Two, HAS_KEYS, &[1, 0, 0, 0, 0]);
        assert_eq!(poll_once(again.as_mut()), Poll::Ready(Choice::Exit));
        exit(0);
    }
    if scenario() == 40 || (scenario() == 41 && resumed()) {
        assert_eq!(PHASE.load(Ordering::Relaxed), 4);
        let mut usb = false;
        let mut relay = pin!(dygma_neuron_wireless::bridge::dock::serve(
            IdleDock,
            input,
            &keypad,
            || 2,
            |_| Some(core::mem::replace(&mut usb, true))
        ));
        assert!(poll_once(relay.as_mut()).is_pending());
        assert!(poll_once(relay.as_mut()).is_ready());
        assert!(matches!(
            poll_once(task.as_mut()),
            Poll::Ready(Ok((None, _)))
        ));
        assert_eq!(DISABLED.load(Ordering::Relaxed), 2);
        assert_eq!(occupied[slot as usize], resumed());
        assert_eq!(
            poll_once(keypad.choose(occupied)),
            Poll::Ready(Choice::Exit)
        );
        exit(0);
    }
    if resumed() {
        assert_eq!(SUBSCRIPTIONS.load(Ordering::Relaxed), 6);
        assert_eq!(PHASE.load(Ordering::Relaxed), 4);
    } else {
        finish_pairing();
        if let Poll::Ready(result) = poll_once(task.as_mut()) {
            return result.map(|r| r.0.unwrap());
        }
    }
    bridge.tick(2, [true; 2]);
    send(&bridge, One, HAS_KEYS, &[0, 2, 0, 0, 0]);
    assert!(poll_once(task.as_mut()).is_pending());
    send(&bridge, One, HAS_KEYS, &[0; 5]);
    assert!(poll_once(task.as_mut()).is_pending());
    assert_eq!(SENT.load(Ordering::Relaxed), 3);
    if scenario() == 52 && !resumed() {
        crate::SETTLE.store(1, Ordering::Relaxed);
        assert!(poll_once(task.as_mut()).is_pending());
        assert_eq!(SUBSCRIPTIONS.load(Ordering::Relaxed), u32::from(LIVE_SAVE));
        crate::SETTLE.store(1, Ordering::Relaxed);
        for _ in 0..40 {
            assert!(poll_once(task.as_mut()).is_pending());
        }
        assert_eq!(
            FLASHED.load(Ordering::Relaxed),
            if LIVE_SAVE { 0x1_000c } else { 0 }
        );
        send(&bridge, One, HAS_KEYS, &[0, 2, 0, 0, 0]);
        assert!(poll_once(task.as_mut()).is_pending());
        send(&bridge, One, HAS_KEYS, &[0; 5]);
        assert!(poll_once(task.as_mut()).is_pending());
        assert_eq!(SENT.load(Ordering::Relaxed), 5);
        PHASE.store(10, Ordering::Relaxed);
        raise();
    } else if !resumed() {
        for now in [10, 510, 1010] {
            for port in [One, Two] {
                send_at(&bridge, port, HAS_KEYS, &[1, 0, 0, 0, 0], now);
            }
            assert!(poll_once(task.as_mut()).is_pending());
        }
        send_at(&bridge, One, HAS_KEYS, &[0; 5], 1030);
        send_at(&bridge, Two, HAS_KEYS, &[0; 5], 1050);
    } else {
        PHASE.store(10, Ordering::Relaxed);
        raise();
    }
    let Poll::Ready(result) = poll_once(task.as_mut()) else {
        panic!()
    };
    result.map(|r| r.0.unwrap())
}

#[inline(never)]
fn persist(complete: Completed, mut store: Bonds, flash: &mut Flash) {
    block_on(complete.save(&mut store, flash)).unwrap();
}

pub(crate) fn run() -> ! {
    use dygma_device::defy::trial::typing;
    use embassy_nrf::interrupt::InterruptExt;
    let mut flash = Flash::new();
    let mut initial = block_on(Bonds::load(&mut flash)).unwrap();
    if scenario() == 52 {
        mapped().fill(0xff);
    }
    s140::DOCKED.store(scenario() == 52, Ordering::Relaxed);
    let result = attempt(&mut initial);
    let failure = match scenario() {
        24 => Some((Stage::STOP, 6, 0xb2)),
        25 => Some((Stage::STOP, 8, 0x76)),
        29 => Some((Stage::SECURITY, 1, 0x1a)),
        30 => Some((Stage::STACK, 1, 0x12)),
        _ => None,
    };
    if let Some(reason) = failure {
        assert_eq!(result.err(), Some(reason));
        assert!(block_on(Bonds::load(&mut flash)).unwrap().peer().is_none());
        exit(0);
    }
    let complete = result.unwrap();
    if scenario() == 52 {
        assert_eq!(complete.detail, 5);
        assert_eq!(complete.unsaved(), !LIVE_SAVE);
    } else {
        assert_eq!(complete.detail, 3 | typing::CORNERS);
        assert!(complete.unsaved());
    }
    SUBSCRIPTIONS.store(0, Ordering::Relaxed);
    assert_eq!(DISABLED.load(Ordering::Relaxed), 2);
    if scenario() == 52 && LIVE_SAVE {
        use embedded_storage_async::nor_flash::NorFlash;
        let base = dygma_device::defy::memory::BONDS.start;
        block_on(flash.write(base, mapped())).unwrap();
    } else {
        persist(complete, initial, &mut flash);
    }

    interrupt::EGU2_SWI2.disable();
    for value in [&STEP, &ITEM, &CLOCK, &PHASE, &PUBLIC, &SENT, &DISABLED] {
        value.store(0, Ordering::Relaxed);
    }
    RESUME.store(1, Ordering::Relaxed);
    let mut reloaded = block_on(Bonds::load(&mut flash)).unwrap();
    assert_eq!(Peer::load(&reloaded).unwrap().attributes(), ATTRIBUTES);
    let next = attempt(&mut reloaded);
    let failure = match scenario() {
        19 => Some((Stage::SECURITY, 4, 0x10)),
        20 => Some((Stage::SECURITY, 4, 0x114)),
        21 => Some((Stage::SECURITY, 4, 0x1a)),
        26 => Some((Stage::SECURITY, 8, 0x86)),
        27 => Some((Stage::SECURITY, 4, 0x13)),
        22 if !cfg!(feature = "ble-config") => Some((Stage::CONNECT, 11, 0xb1)),
        23 => Some((Stage::HID, 5, 0xad)),
        _ => None,
    };
    assert_eq!(DISABLED.load(Ordering::Relaxed), 2);
    if let Some(reason) = failure {
        assert_eq!(next.err(), Some(reason));
        assert_eq!(SENT.load(Ordering::Relaxed), 0);
    } else {
        let next = next.unwrap();
        assert_eq!(next.detail, 3);
        assert_eq!(next.unsaved(), scenario() != 52);
        if scenario() != 52 {
            persist(next, reloaded, &mut flash);
        }
    }
    let after = block_on(Bonds::load(&mut flash)).unwrap();
    let peer = Peer::load(&after).unwrap();
    assert_eq!(peer.identity(), &identity());
    assert_eq!(
        peer.attributes(),
        if scenario() == 28 { [8; 9] } else { ATTRIBUTES }
    );
    exit(0)
}

pub(super) fn dispatch(id: u8, [a, b, c, d]: [u32; 4]) -> Option<u32> {
    static LOCAL_SLOT: AtomicU32 = AtomicU32::new(0);
    let slot = scenario() % 5;
    match id {
        0x6d => {
            assert_ne!(slot, 0);
            write(a, [2u8, 42, 3, 4, 5, 6, 0xc1]);
        }
        0x6c => {
            assert_ne!(slot, 0);
            assert_eq!(bytes::<7>(a), [2, 42 ^ slot as u8, 3, 4, 5, 6, 0xc1]);
            assert_eq!(LOCAL_SLOT.swap(slot, Ordering::Relaxed), 0);
        }
        0x6f => {
            assert!(resumed());
            assert_eq!(FILTER.fetch_add(1, Ordering::Relaxed), 0);
            assert_eq!((b, c, d), (0, 1, 0));
            assert_eq!(bytes::<23>(read(a)), identity());
        }
        0x6e => {
            assert_eq!(
                FILTER.swap(2, Ordering::Relaxed),
                u32::from(scenario() != 31)
            );
            assert_eq!((b, c, d), (1, 0, 0));
            assert_eq!(bytes::<7>(read(a)), ADDRESS);
        }
        0x72 => {
            assert_eq!(LOCAL_SLOT.swap(0, Ordering::Relaxed), slot);
            assert_eq!(
                FILTER.load(Ordering::Relaxed),
                if resumed() { 2 } else { 0 }
            );
            assert_eq!(read(c + 20), if resumed() { 258 } else { 256 });
            return None;
        }
        0xb1 if cfg!(feature = "ble-config") && resumed() && scenario() == 22 && b == 0 => {
            assert_eq!((a, c, d), (3, 0, 0));
        }
        0xb1 if resumed() => {
            assert_ne!(scenario(), 19);
            assert_eq!((a, c, d), (3, 9, 0));
            assert_eq!(bytes::<9>(b), ATTRIBUTES);
            if scenario() == 22 {
                return Some(11);
            }
        }
        0x86 => {
            if scenario() == 18 {
                assert_eq!(INDICATION.load(Ordering::Relaxed), 2);
            }
            assert!(resumed());
            assert!(!matches!(scenario(), 19 | 20 | 27));
            assert_eq!((a, c, d), (3, 0, 0));
            assert_eq!(bytes::<17>(b), key());
            if scenario() == 26 {
                return Some(8);
            }
        }
        0xad => {
            assert!(resumed() || scenario() == 52);
            assert_eq!(PHASE.load(Ordering::Relaxed), if resumed() { 4 } else { 8 });
            let i = SUBSCRIPTIONS.fetch_add(1, Ordering::Relaxed);
            assert_eq!((a, b, read(c), d), (3, 11 + 4 * i, 2, 0));
            write(
                read(c + 4),
                if i == 5 && scenario() == 23 {
                    2u16
                } else {
                    u16::from(i == 0)
                },
            );
        }
        0x76 => {
            assert_eq!((a, b), (3, 0x13));
            if scenario() == 25 {
                return Some(8);
            }
            PHASE.store(10, Ordering::Relaxed);
            raise();
        }
        0xb2 => {
            assert_eq!(
                PHASE.load(Ordering::Relaxed),
                if scenario() == 52 && LIVE_SAVE { 8 } else { 11 }
            );
            assert_eq!((a, d), (3, 0));
            assert_eq!(u16::from_le_bytes(bytes(c)), MAX_ATTRIBUTES as u16);
            write(
                b,
                if resumed() && scenario() == 28 {
                    [8; 9]
                } else {
                    ATTRIBUTES
                },
            );
            write(
                c,
                if scenario() == 24 {
                    MAX_ATTRIBUTES as u16 + 1
                } else {
                    9u16
                },
            );
        }
        0x28 => {
            let at = a * 4096;
            assert_eq!(
                (scenario(), at),
                (52, dygma_device::defy::memory::BONDS.start)
            );
            mapped()[..4096].fill(0xff);
            FLASHED.fetch_add(0x1_0000, Ordering::Relaxed);
            WRITTEN.store(1, Ordering::Relaxed);
            raise();
        }
        0x29 => {
            assert_eq!((scenario(), d), (52, 0));
            let at = (a - dygma_device::defy::memory::BONDS.start) as usize;
            for (i, to) in mapped()[at..at + 4 * c as usize].iter_mut().enumerate() {
                assert_eq!(*to, 0xff);
                *to = bytes::<1>(b + i as u32)[0];
            }
            FLASHED.fetch_add(1, Ordering::Relaxed);
            WRITTEN.store(1, Ordering::Relaxed);
            raise();
        }
        0x11 => assert_eq!(DISABLED.fetch_add(1, Ordering::Relaxed), 0),
        0x12 => {
            assert_eq!(DISABLED.fetch_add(1, Ordering::Relaxed), 1);
            write(a, u8::from(scenario() == 30));
        }
        0x31 | 0x7f | 0x81 | 0x80 if resumed() => panic!(),
        _ => return None,
    }
    Some(0)
}
