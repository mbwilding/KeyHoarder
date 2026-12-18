use super::*;

pub(super) fn exercise(pages: &[u8; image::SIZE]) {
    let hooks = [0x44054, 0x44068, 0x4b9ac, 0x49098, 0x40d28, 0x40ca8];
    crate::with_hooks(hooks.map(|at| (at, no as *const ())), || {
        for reverse in [false, true] {
            replay_profile(pages, reverse);
        }
    });
    print(b"seal matched 86 profile edits and 172 readbacks\n\0");
}

fn load(pages: &[u8; image::SIZE]) {
    initialise(pages);
    preferences::initialise(pages);
    crate::timings::initialise_serial(pages);
    shift::initialise(false);
    shift::initialise(true);
    for (i, &b) in pages[..4].iter().enumerate() {
        put(header::HEADER + i, b);
    }
}

#[inline(never)]
fn replay_profile(pages: &[u8; image::SIZE], reverse: bool) {
    let mut rust = image::restore(pages).unwrap();
    let mut store = Eeprom::begin(*pages);
    load(pages);
    eeprom::begin_upload(&store);
    let start = if reverse { u32::MAX - 20 } else { 0u32 };
    eeprom::poll_upload(&mut store, start);
    let mut args = [0; CAPACITY];
    enum Phase {
        Write,
        Live,
        Reload,
    }
    for phase in [Phase::Write, Phase::Live, Phase::Reload] {
        if matches!(phase, Phase::Reload) {
            rust = image::restore(store.pages()).unwrap();
            load(store.pages());
        }
        for step in 0..43 {
            let name = image::backup_commands()
                .nth(if reverse { 42 - step } else { step })
                .unwrap();
            let mut buf = [0; 32];
            buf[..name.len()].copy_from_slice(name.as_bytes());
            let cmd = core::ffi::CStr::from_bytes_until_nul(&buf).unwrap();
            let now = start.wrapping_add(step as u32);
            let len = if matches!(phase, Phase::Write) {
                eeprom::set_time(now);
                fixture::input(name, &mut args)
            } else {
                0
            };
            put(header::MOVED, 255);
            compare(&mut rust, cmd, &args[..len]);
            if matches!(phase, Phase::Write) {
                assert_eq!(
                    store.capture(&mut rust, now).unwrap(),
                    name != "wireless.rf.channelHop"
                );
                for (i, &b) in store.buffer().iter().enumerate() {
                    if get(IMAGE + i) != b {
                        print(cmd.to_bytes_with_nul());
                        fail(b" profile buffer\0");
                    }
                }
            }
            eeprom::check(&store);
        }
        if matches!(phase, Phase::Write) {
            let last = start.wrapping_add(if reverse { 42 } else { 41 });
            assert_eq!(store.timer_start(), Some(last));
            eeprom::poll_upload(&mut store, last.wrapping_add(1000));
            assert_eq!(store.pages(), pages);
            eeprom::poll_upload(&mut store, last.wrapping_add(1001));
            assert_eq!(store.pages(), store.buffer());
        }
    }
}
