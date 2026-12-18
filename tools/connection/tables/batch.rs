use super::*;
use crate::eeprom;
use image::eeprom::{Eeprom, Operation, Outcome};

const TABLES: [(usize, &core::ffi::CStr, usize, u8); 6] = [
    (0x462ed, c"macros.map", SIZE, 1),
    (0x48025, c"keymap.custom", KEYS, 1),
    (0x47555, c"superkeys.map", 774, 2),
    (0x45b31, c"combos.map", 289, 33),
    (0x407dd, c"palette", 64, 1),
    (0x3fea9, c"colormap.map", 1780, 1),
];

fn value(table: usize, i: usize) -> u16 {
    match table {
        0 if i + 2 >= SIZE => 0,
        0 => 11,
        1 => [53980, 4, 53981, 65535, 0x104, 0x48e9][i % 6],
        2 => [4, 224, 1, 1, 1, 1][i % 6],
        3 if i == 0 => 32,
        3 => [1, 2, 0, 0, 0, 0, 0, 0, 4][(i - 1) % 9],
        4 => (i * 17) as u8 as u16,
        _ => (i * 7 % 16) as u16,
    }
}

fn initialise(pages: &[u8; image::SIZE]) {
    for (i, &b) in pages.iter().enumerate() {
        put(IMAGE + i, b);
    }
    colour::initialise();
    combos::initialise(pages);
    roles::initialise();
    let load: extern "C" fn(usize) = unsafe { core::mem::transmute(0x470c9usize) };
    unsafe {
        core::ptr::write_bytes(roles::MANAGER as *mut u8, 0, 2392);
    }
    load(roles::MANAGER);
    put(header::VALID, 0);
}

fn arguments(index: usize, len: usize, bound: bool, args: &mut [u8; CAPACITY]) -> usize {
    let mut used = 0;
    for i in 0..len {
        if i != 0 {
            args[used] = b' ';
            used += 1;
        }
        used += decimal(
            &mut args[used..],
            if index == 1 && !bound {
                4
            } else {
                value(index, i)
            },
        );
    }
    used
}

#[inline(never)]
fn replay(pages: &[u8; image::SIZE], start: usize, reverse: bool, timed: bool) {
    let mut rust = image::restore(pages).unwrap();
    let mut store = Eeprom::begin(*pages);
    let base = if reverse { u32::MAX - 3 } else { 0 };
    let time = |n| base.wrapping_add(n);
    if timed {
        eeprom::begin_upload(&store);
        if start % 2 == 0 {
            eeprom::poll_upload(&mut store, base);
        }
    } else {
        assert_eq!(store.poll(base), Operation::Idle);
    }
    initialise(pages);
    let mut args = [0; CAPACITY];
    for step in 0..6 {
        let index = (start + if reverse { 6 - step } else { step }) % 6;
        let (entry, name, len, commits) = TABLES[index];
        let used = arguments(index, len, start < 3, &mut args);
        let now = time(step as u32);
        eeprom::set_time(now);
        put(COMMIT, 0);
        compare(&mut rust, entry, name, &args[..used]);
        assert!(store.capture(&mut rust, now).unwrap());
        for (i, &b) in store.buffer().iter().enumerate() {
            assert_eq!(get(IMAGE + i), b);
        }
        assert_eq!(store.pages(), pages);
        compare(&mut rust, entry, name, b"");
        if timed {
            eeprom::check(&store);
        } else {
            assert_eq!(get(COMMIT), commits);
        }
    }
    if timed {
        if start % 2 != 0 {
            eeprom::poll_upload(&mut store, time(23));
        }
        let last = if start % 2 == 0 { 5 } else { 23 };
        assert_eq!(store.timer_start(), Some(time(last)));
        eeprom::poll_upload(&mut store, time(last + 1000));
        assert_eq!(store.pages(), pages);
        eeprom::poll_upload(&mut store, time(last + 1001));
    } else {
        assert_eq!(store.poll(time(1005)), Operation::Idle);
        assert_eq!(store.poll(time(1006)), Operation::Erase);
        assert_eq!(store.finish(Outcome::Completed), Operation::Write);
        assert_eq!(store.finish(Outcome::Completed), Operation::Idle);
    }
    assert_eq!(store.buffer(), store.pages());
    let mut cold = image::restore(store.pages()).unwrap();
    for (entry, name, _, _) in TABLES {
        compare(&mut rust, entry, name, b"");
        compare(&mut cold, entry, name, b"");
    }
    if timed {
        publication(pages, store.pages(), start, reverse);
        for restart in [false, true] {
            for (index, (entry, name, len, _)) in TABLES.into_iter().enumerate() {
                if restart {
                    store = Eeprom::begin(*store.pages());
                    cold = image::restore(store.pages()).unwrap();
                    initialise(store.pages());
                    eeprom::begin_upload(&store);
                }
                let focus = if restart { &mut cold } else { &mut rust };
                let now = time(2000 + index as u32 * 2000);
                eeprom::poll_upload(&mut store, now);
                let used = arguments(index, len, start < 3, &mut args);
                eeprom::set_time(now);
                compare(focus, entry, name, &args[..used]);
                assert!(store.capture(focus, now).unwrap());
                assert_eq!(store.pages(), store.buffer());
                assert_eq!(
                    store.pending(),
                    !restart || (name == c"superkeys.map" && start < 3)
                );
                for (i, &b) in store.buffer().iter().enumerate() {
                    assert_eq!(get(IMAGE + i), b);
                }
                eeprom::check(&store);
                eeprom::poll_upload(&mut store, now.wrapping_add(1001));
                assert!(!store.pending());
                compare(focus, entry, name, b"");
            }
        }
    }
}

pub(super) fn exercise(pages: &[u8; image::SIZE], timed: bool) {
    let hooks = [0x44054, 0x44068, 0x4b9ac, 0x49098];
    let saved = hooks.map(|at| [read(at), read(at + 4)]);
    for at in hooks {
        redirect(at, no as *const ());
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    for start in 0..6 {
        for reverse in [false, true] {
            replay(pages, start, reverse, timed);
        }
    }
    for (at, [a, b]) in hooks.into_iter().zip(saved) {
        word(at, a as u32);
        word(at + 4, b as u32);
    }
    unsafe {
        core::arch::asm!("dsb", "isb");
    }
    if timed {
        print(b"seal matched 49224 journal boundaries and 12 unchanged retries\n\0");
        print(b"seal matched 72 warm and 72 cold repeated uploads\n\0");
        print(b"seal matched 12 release saves and 72 timed uploads\n\0");
    } else {
        print(b"seal matched 12 save orders and 72 complete buffers\n\0");
    }
}

#[inline(never)]
fn publication(before: &[u8; image::SIZE], after: &[u8; image::SIZE], start: usize, reverse: bool) {
    use image::journal::{Journal, Operation as Request, Progress, Runtime};
    use image::writer::{Completion, Input};

    let mut runtime = Runtime::default();
    let mut slot = core::mem::MaybeUninit::<Journal>::uninit();
    let (focus, mut controller) = runtime
        .open_parts(&mut slot, before, &[0xff; image::SIZE], [255; 4])
        .unwrap();
    let mut args = [0; CAPACITY];
    let mut now = if reverse { u32::MAX - 3 } else { 0 };
    for retry in [false, true] {
        for step in 0..6 {
            let index = (start + if reverse { 6 - step } else { step }) % 6;
            let (_, name, len, _) = TABLES[index];
            let used = arguments(index, len, start < 3, &mut args);
            feed(focus, name.to_bytes());
            feed(focus, b" ");
            feed(focus, &args[..used]);
            ack(focus);
            assert_eq!(
                controller.poll_transaction(&mut Input::Live(focus), now),
                Progress::Wait(1001)
            );
            now = now.wrapping_add(1);
        }
        now = now.wrapping_add(999);
        assert_eq!(
            controller.poll_transaction(&mut Input::Live(focus), now),
            Progress::Wait(1)
        );
        now = now.wrapping_add(1);
        let mut requests = 0;
        let mut boundaries = 0;
        let mut active = if retry { after } else { before };
        for _ in 0..1024 {
            match controller.poll_transaction(&mut Input::Live(focus), now) {
                Progress::Idle => break,
                Progress::More => (),
                Progress::Submitted(ticket) => {
                    assert!(!retry);
                    assert_eq!(controller.journal().selected(), active);
                    let pending = controller.pending(ticket).unwrap();
                    let operation = pending.operation();
                    let units = pending.units();
                    match requests {
                        34 => assert_eq!(operation, Request::Publish),
                        69 => assert_eq!(operation, Request::Retire),
                        0 | 35 => assert_eq!(operation, Request::Erase),
                        _ => assert!(matches!(operation, Request::Program { .. })),
                    }
                    for unit in 0..units {
                        assert!(controller.pending(ticket).unwrap().apply(unit..unit + 1));
                        if operation == Request::Publish {
                            active = after;
                        }
                        assert_eq!(controller.journal().selected(), active);
                        boundaries += 1;
                    }
                    assert!(controller.complete(now, ticket, Completion::Success));
                    requests += 1;
                }
                _ => fail(b"journal progress\0"),
            }
        }
        assert_eq!(
            controller.poll_transaction(&mut Input::Live(focus), now),
            Progress::Idle
        );
        assert_eq!(boundaries, if retry { 0 } else { 4102 });
        assert_eq!(requests, if retry { 0 } else { 70 });
        assert_eq!(controller.journal().selected(), after);
        assert!(!controller.journal().recovering());
        for (entry, name, _, _) in TABLES {
            compare(focus, entry, name, b"");
        }
    }
}
