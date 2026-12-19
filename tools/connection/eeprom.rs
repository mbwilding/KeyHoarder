#[path = "eeprom/metadata.rs"]
mod metadata;
#[path = "eeprom/services.rs"]
mod services;
use super::{
    fail, get, print, put,
    radio::{EEPROM, IMAGE, no},
    redirect, word,
};

const SIZE: usize = 8192;
use defy_core::focus::image::eeprom as model;
use model::{Eeprom, Operation, Outcome};

const CLOCK: usize = 0x20011eb0;
const FLAGS: usize = 0x2000cdf8;
const STORE: usize = 0x20009c90;
const STATE: usize = 0x20034000;
const PAGES: usize = 0x20036000;
const BASE: u32 = 0x12340000;

extern "C" fn address() -> u32 {
    BASE
}

extern "C" fn resume() {
    let phase = get(STATE);
    if !(1..=2).contains(&phase) || get(FLAGS + phase as usize - 1) != 0 {
        fail(b"EEPROM wait\0");
    }
    let callback: extern "C" fn(&[u32; 2]) = unsafe { core::mem::transmute(0x3f471usize) };
    let attempt = get(STATE + 3);
    let delay = get(STATE + 4);
    if attempt == 0 && delay != 0 {
        callback(&[3 - phase as u32, 4]);
    }
    if attempt == delay {
        callback(&[3 - phase as u32, 0]);
        put(STATE + 3, 0);
    } else {
        put(STATE + 3, attempt + 1);
    }
    put(STATE + 2, get(STATE + 2) + 1);
}

extern "C" fn erase(store: usize, address: u32, pages: u32, context: usize) -> u32 {
    if (store, address, pages, context) != (STORE, BASE, 2, 0) || get(STATE) != 0 {
        fail(b"EEPROM erase\0");
    }
    put(STATE, 1);
    if get(STATE + 1) & 1 != 0 {
        return 4;
    }
    unsafe {
        core::ptr::write_bytes(PAGES as *mut u8, 0xff, SIZE);
    }
    0
}

extern "C" fn write(store: usize, address: u32, source: usize, size: usize, context: usize) -> u32 {
    if (store, address, source, size, context) != (STORE, BASE, IMAGE, SIZE, 0) || get(STATE) != 1 {
        fail(b"EEPROM write\0");
    }
    put(STATE, 2);
    if get(STATE + 1) & 2 != 0 {
        return 4;
    }
    for i in 0..SIZE {
        put(PAGES + i, get(PAGES + i) & get(IMAGE + i));
    }
    0
}

pub(super) fn check(model: &Eeprom) {
    if model.pending() != (get(EEPROM + 8) != 0) {
        fail(b"EEPROM pending\0");
    }
    let clock = unsafe { core::ptr::read_volatile((EEPROM + 12) as *const u32) };
    if model.timer_start() != (get(EEPROM + 10) == 0).then_some(clock) {
        fail(b"EEPROM timer\0");
    }
    if unsafe { &*(PAGES as *const [u8; SIZE]) } != model.pages() {
        fail(b"EEPROM pages\0");
    }
}

fn sample(model: &mut Eeprom, now: u32, immediate: bool, errors: u8) {
    put(STATE, 0);
    services::prepare();
    put(STATE + 1, errors);
    put(STATE + 2, 0);
    put(STATE + 3, 0);
    word(CLOCK, now);
    let op = if immediate {
        let flush: extern "C" fn(usize) = unsafe { core::mem::transmute(0x3f701usize) };
        flush(EEPROM);
        model.flush()
    } else {
        let poll: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x3f7b9usize) };
        poll(EEPROM, 1000);
        model.poll(now)
    };
    services::check(op == Operation::Erase);
    if op == Operation::Erase {
        if get(STATE) != 2
            || get(STATE + 2) != (2 - errors.count_ones() as u8) * (1 + get(STATE + 4))
        {
            fail(b"EEPROM requests\0");
        }
        let outcome = |mask| {
            if errors & mask == 0 {
                Outcome::Completed
            } else {
                Outcome::Rejected
            }
        };
        if get(STATE + 4) != 0 && errors & 1 == 0 {
            assert_eq!(
                model.clone().finish(Outcome::CallbackError),
                Operation::Blocked
            );
        }
        assert_eq!(model.finish(outcome(1)), Operation::Write);
        if get(STATE + 4) != 0 && errors & 2 == 0 {
            assert_eq!(
                model.clone().finish(Outcome::CallbackError),
                Operation::Blocked
            );
        }
        assert_eq!(model.finish_at(outcome(2), now), Operation::Idle);
    } else if op != Operation::Idle || get(STATE) != 0 {
        fail(b"EEPROM early save\0");
    }
    check(model);
}

fn commit(model: &mut Eeprom, now: u32) {
    word(CLOCK, now);
    let request: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x3f641usize) };
    if request(EEPROM) != 1 {
        fail(b"EEPROM commit\0");
    }
    model.commit(now);
    check(model);
}

fn layout() {
    const MBR_WORD: usize = 0xff8;
    let saved = unsafe { core::ptr::read_volatile(MBR_WORD as *const u32) };
    let start: extern "C" fn() -> u32 = unsafe { core::mem::transmute(0x3f447usize) };
    for (loader, base) in [(0x75000, 0x73000), (0x77000, 0x75000)] {
        word(MBR_WORD, loader);
        assert_eq!(start(), base);
    }
    word(MBR_WORD, saved);
    print(b"eeprom matched two release MBR layouts\n\0");
}

pub fn exercise() {
    layout();
    services::run(|| {
        for flags in 0..8 {
            schedules(flags);
        }
        assert_eq!(services::yields(), 56_320);
        metadata::exercise();
    });
    print(b"eeprom matched 2048 schedules and 56320 stock yields\n\0");
}

fn initial() -> Eeprom {
    word(EEPROM + 8, 1 << 16);
    word(EEPROM + 12, 0);
    unsafe {
        core::ptr::write_bytes(PAGES as *mut u8, 0x55, SIZE);
        core::ptr::write_bytes(IMAGE as *mut u8, 0x55, SIZE);
    }
    Eeprom::begin([0x55; SIZE])
}

fn schedules(flags: u8) {
    word(0x20009cc8, 0);
    word(EEPROM, IMAGE as u32);
    word(EEPROM + 4, SIZE as u32);
    for case in 0..=255u8 {
        services::configure((case & !7) | flags);
        put(STATE + 4, if case & 128 == 0 { 0 } else { 8 });
        let base: u32 = if case & 4 == 0 { 0 } else { u32::MAX - 512 };
        let t = |elapsed| base.wrapping_add(elapsed);
        let mut model = initial();
        commit(&mut model, t(0));
        if case & 8 != 0 {
            sample(&mut model, t(1), false, 0);
        }
        let mut next = *model.buffer();
        next[1896] = 0xaa;
        model.put(&next);
        put(IMAGE + 1896, 0xaa);
        put(EEPROM + 9, 1);
        commit(&mut model, t(2));
        sample(&mut model, t(3), false, 0);
        if case & 16 != 0 {
            commit(&mut model, t(4));
        }
        if case & 32 != 0 {
            next[SIZE - 1] = 0x80;
            put(IMAGE + SIZE - 1, 0x80);
            model.put(&next);
        }
        let start = model.timer_start().unwrap();
        sample(&mut model, start.wrapping_add(1000), false, 0);
        sample(
            &mut model,
            start.wrapping_add(1001),
            case & 64 != 0,
            case & 3,
        );
        sample(&mut model, t(1100), false, 0);
        sample(&mut model, t(2101), false, 0);
        commit(&mut model, t(2102));
        sample(&mut model, t(2103), true, 0);
    }
}

pub(super) fn begin_upload(model: &Eeprom) {
    word(0x20009cc8, 0);
    word(EEPROM + 8, 1 << 16);
    word(EEPROM + 12, 0);
    for (i, &b) in model.pages().iter().enumerate() {
        put(PAGES + i, b);
    }
    check(model);
}

pub(super) fn set_time(now: u32) {
    word(CLOCK, now);
}

pub(super) fn poll_upload(model: &mut Eeprom, now: u32) {
    services::run(|| {
        services::configure(0x79);
        put(STATE + 4, 2);
        sample(model, now, false, 0);
    });
}
