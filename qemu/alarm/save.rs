const REGION: usize = 0x6f000;
const SLOT: usize = 0x3000;
const REGION_END: usize = REGION + 2 * SLOT;
const STOCK: usize = 0x75000;
const STOCK_END: usize = 0x77000;
const FIXTURE: usize = 0x150000;
const MAGIC: u32 = 0x3153_424b;
const PARTIAL: usize = 0x2000c518;
const PARTIAL_CFG: usize = 0x2000c51c;

const UPLOAD: usize = 0;
const QUERIES: usize = 2;
const PROFILE: usize = 3;
const PROFILE_REGION: usize = 4;
const DEFAULTS: usize = 5;
const DEFAULT_REGION: usize = 6;

static EXPECTED: [core::sync::atomic::AtomicUsize; 2] =
    [const { core::sync::atomic::AtomicUsize::new(0) }; 2];

fn profile_capture(offset: usize, bytes: &[u8]) {
    let start = EXPECTED[0].load(Ordering::Relaxed);
    if start == 0 {
        return capture(offset, bytes);
    }
    assert!(offset + bytes.len() <= EXPECTED[1].load(Ordering::Relaxed));
    let expected =
        unsafe { core::slice::from_raw_parts((start + offset) as *const u8, bytes.len()) };
    assert!(
        bytes == expected,
        "configuration reply mismatch at {offset}"
    );
}

/// The length prefixed blobs of the generated fixture: upload frames, their replies, query
/// frames, profile replies, profile region, default replies and default region.
fn blob(index: usize) -> &'static [u8] {
    let mut at = FIXTURE;
    for i in 0.. {
        let length = unsafe { core::ptr::read_unaligned(at as *const u32) } as usize;
        assert!(length > 0 && length <= 32768);
        let bytes = unsafe { core::slice::from_raw_parts((at + 4) as *const u8, length) };
        if i == index {
            return bytes;
        }
        at += length + 4;
    }
    unreachable!()
}

/// Sends the frames in blob `input` and checks every reply frame against blob `replies`.
fn stream(thread: &'static Executor, bus: &usb::Traffic, input: usize, replies: usize) {
    let (input, reply) = (blob(input), blob(replies));
    EXPECTED[0].store(reply.as_ptr() as usize, Ordering::Relaxed);
    EXPECTED[1].store(reply.len(), Ordering::Relaxed);
    bus.output_len.set(0);
    bus.input.set(input);
    for _ in 0..8192 {
        USB_WAKE.wake();
        service(thread, true);
        assert_eq!(get(PARTIAL), 0);
        if bus.output_len.get() == reply.len() && bus.input.get().is_empty() {
            EXPECTED[0].store(0, Ordering::Relaxed);
            return;
        }
    }
    panic!("configuration stream stalled");
}

fn erase_slice(page: usize, slices: &mut [u32; 6]) -> u32 {
    assert!(
        (REGION..REGION_END).contains(&page) && page % 4096 == 0,
        "erase {page:#x}"
    );
    assert_eq!(get(PARTIAL_CFG), 1);
    put(PARTIAL, 0);
    let index = (page - REGION) / 4096;
    slices[index] += 1;
    assert!(slices[index] <= 100);
    if slices[index] < 100 {
        return 0;
    }
    for addr in (page..page + 4096).step_by(4) {
        put(addr, u32::MAX);
    }
    1 << index
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn header(slot: usize) -> Option<(u32, usize)> {
    let base = REGION + slot * SLOT;
    let bytes = unsafe { core::slice::from_raw_parts(base as *const u8, 24) };
    (get(base) == MAGIC && get(base + 20) == crc32(&bytes[..20]))
        .then(|| (get(base + 8), get(base + 12) as usize))
}

fn slot_blank(slot: usize) -> bool {
    (REGION + slot * SLOT..REGION + (slot + 1) * SLOT)
        .step_by(4)
        .all(|addr| get(addr) == u32::MAX)
}

/// Whether slot 0 holds exactly the first slot of a generated region.
fn first_slot_is(region: usize) -> bool {
    let expected = &blob(region)[..SLOT];
    let flash = unsafe { core::slice::from_raw_parts(REGION as *const u8, SLOT) };
    flash == expected
}

fn preload() {
    let region = blob(PROFILE_REGION);
    assert_eq!(region.len(), 2 * SLOT);
    for (i, word) in region.as_chunks::<4>().0.iter().enumerate() {
        put(REGION + 4 * i, u32::from_le_bytes(*word));
    }
    assert_eq!(header(0).map(|h| h.0), Some(1));
}

fn save(
    thread: &'static Executor,
    bus: &usb::Traffic,
    id: u32,
    inject: u32,
) -> config_protocol::SaveState {
    let request = send(bus, &Request::Save);
    let mut erased = 0u32;
    let mut slices = [0; 6];
    let mut last_erase = None;
    let mut injected = false;
    for _ in 0..16384 {
        if get(SET) == CC0 {
            put(COUNTER, get(CC));
            fire();
        }
        USB_WAKE.wake();
        service(thread, true);
        let page = get(PARTIAL) as usize;
        if page != 0 {
            let now = get(COUNTER);
            if let Some(last) = last_erase {
                assert!(now - last >= 33);
            }
            last_erase = Some(now);
            erased |= erase_slice(page, &mut slices);
            // A scanner interrupt alone must not start the next flash operation.
            service(thread, true);
            assert_eq!(get(PARTIAL), 0);
        }
        let erases = erased.count_ones();
        let written = (REGION..REGION_END)
            .step_by(4)
            .filter(|&addr| get(addr) != u32::MAX && get(addr) != 0)
            .count();
        if !injected && erases >= 3 && written >= 64 && inject != 0 {
            match inject {
                1 => put(0x20007438, 1),
                2 => put(0x2000d100, 1),
                3 => {
                    let start = REGION + if id == 47 { 0 } else { SLOT } + 32;
                    put(start, get(start) ^ 1);
                }
                _ => unreachable!(),
            }
            injected = true;
        }
        if let Some(response) = reply(bus, request) {
            assert!(
                matches!(erased, 0b111 | 0b111000) && slices.iter().sum::<u32>() == 300,
                "case {id} erased {erased:#b} in {slices:?}"
            );
            assert_eq!(injected, inject != 0);
            let Response::Save(state) = response else {
                panic!("case {id} save reply {response:?}")
            };
            return state;
        }
    }
    panic!("save {id} did not finish");
}

fn save_test(thread: &'static Executor, id: u32) -> ! {
    use config_protocol::SaveState as State;
    let top = cortex_m::register::msp::read() as usize;
    let floor = top - 96000;
    assert!(floor > 0x20050000);
    for addr in (floor..top - 256).step_by(4) {
        put(addr, 0xabadcafe);
    }
    const READY: usize = 0x2000c400;
    settings_fixture(34);
    put(0xffc, 0x7e000);
    put(0x20008018, u32::MAX);
    put(READY, 1);
    for addr in (0x7f000..0x80000).step_by(4) {
        put(addr, u32::MAX);
    }
    for addr in (REGION..REGION_END).step_by(4) {
        put(addr, u32::MAX);
    }
    put(REGION - 4, 0xabcddcba);
    match id {
        44 => {
            for addr in (STOCK..STOCK_END).step_by(4) {
                put(addr, addr as u32 ^ 0x5a5a_a5a5);
            }
        }
        45 | 54 => preload(),
        48 => {
            preload();
            for offset in (0..SLOT).step_by(4) {
                put(REGION + SLOT + offset, get(REGION + offset));
            }
            let b = REGION + SLOT;
            put(b + 8, 2);
            let bytes = unsafe { core::slice::from_raw_parts(b as *const u8, 20) };
            put(b + 20, crc32(bytes));
            put(b + 64, get(b + 64) ^ 1);
        }
        49 => {
            preload();
            put(REGION + 64, get(REGION + 64) ^ 1);
        }
        50 => put(0xff8, 0x75000),
        51 => put(0x20008014, 0x75000),
        52 => put(0xffc, 0x76000),
        _ => (),
    }
    let stock: [u32; 2048] = core::array::from_fn(|i| get(STOCK + 4 * i));
    let neighbour = get(STOCK_END);
    let bus = cortex_m::singleton!(: usb::Traffic = usb::Traffic {
        verify: Some(profile_capture), ..Default::default()
    })
    .unwrap();
    bus.configurations.set(1);
    thread.spawner().spawn(wired(Some(bus)).unwrap());
    service(thread, false);
    let status = |state| expect(thread, bus, Request::SaveStatus, Response::Save(state));
    let initial = match id {
        45 | 48 | 54 => State::Loaded,
        50..=52 => State::Disabled,
        _ => State::Ready,
    };
    status(initial);
    match id {
        45 | 48 => stream(thread, bus, QUERIES, PROFILE),
        43 | 44 | 49 => stream(thread, bus, QUERIES, DEFAULTS),
        _ => (),
    }
    status(initial);
    let outcome = match id {
        50..=52 => {
            expect(thread, bus, Request::Save, Response::Save(State::Disabled));
            assert!(slot_blank(0) && slot_blank(1));
            "disabled"
        }
        42 => {
            stream(thread, bus, UPLOAD, UPLOAD + 1);
            stream(thread, bus, QUERIES, PROFILE);
            assert_eq!(save(thread, bus, id, 0), State::Saved);
            assert_eq!(header(0).map(|h| h.0), Some(1));
            assert!(first_slot_is(PROFILE_REGION));
            assert!(slot_blank(1));
            assert_eq!(save(thread, bus, id, 0), State::Saved);
            assert_eq!(header(1).map(|h| h.0), Some(2));
            status(State::Saved);
            "two slots"
        }
        43 | 44 => {
            assert_eq!(save(thread, bus, id, 0), State::Saved);
            assert_eq!(header(0).map(|h| h.0), Some(1));
            assert!(first_slot_is(DEFAULT_REGION));
            if id == 44 {
                "stock pages kept"
            } else {
                "first record"
            }
        }
        45 => {
            let before: [u32; 64] = core::array::from_fn(|i| get(REGION + 4 * i));
            assert_eq!(save(thread, bus, id, 0), State::Saved);
            assert_eq!(header(1).map(|h| h.0), Some(2));
            assert!((0..64).all(|i| get(REGION + 4 * i) == before[i]));
            "second slot"
        }
        48 => "older slot",
        49 => {
            assert_eq!(save(thread, bus, id, 0), State::Saved);
            assert_eq!(header(0).map(|h| h.0), Some(1));
            assert!(slot_blank(1));
            "replaced corrupt"
        }
        46 | 47 | 53 => {
            let inject = match id {
                46 => 1,
                53 => 2,
                _ => 3,
            };
            assert_eq!(save(thread, bus, id, inject), State::Failed);
            if id != 47 {
                assert!(header(0).is_none());
            }
            "failed save"
        }
        54 => {
            let before: [u32; 3072] = core::array::from_fn(|i| get(REGION + 4 * i));
            assert_eq!(save(thread, bus, id, 1), State::Failed);
            assert!((0..3072).all(|i| get(REGION + 4 * i) == before[i]));
            assert!(header(1).is_none());
            "kept slot"
        }
        55 => {
            for sequence in 1..=3 {
                assert_eq!(save(thread, bus, id, 0), State::Saved);
                assert_eq!(
                    header(((sequence - 1) % 2) as usize).map(|h| h.0),
                    Some(sequence)
                );
            }
            "wrapped"
        }
        _ => unreachable!(),
    };
    assert!(
        (0..2048).all(|i| get(STOCK + 4 * i) == stock[i]),
        "stock pages changed"
    );
    assert_eq!(get(STOCK_END), neighbour);
    assert_eq!(get(REGION - 4), 0xabcddcba);
    assert_eq!(get(0x2000c504), 0);
    assert_eq!(get(0x2000c508), 0);
    assert_eq!(get(0x7f000), u32::MAX);
    let lowest = (floor..top - 256)
        .step_by(4)
        .find(|&addr| get(addr) != 0xabadcafe)
        .unwrap();
    print(format_args!(
        "stack watermark {} bytes below case entry",
        top - lowest
    ));
    print(format_args!("alarm {id} passed settings store, {outcome}"));
    passed()
}
