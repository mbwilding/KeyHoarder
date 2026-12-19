#[path = "in_place.rs"]
mod in_place;
#[path = "malformed.rs"]
mod malformed;
#[path = "volume.rs"]
mod volume;
use super::*;

pub(super) fn exercise(pages: &[u8; image::SIZE]) {
    let hooks = [
        0x44054, 0x44068, 0x4b9ac, 0x49098, 0x40d28, 0x40ca8, 0x4b00c,
    ];
    crate::with_hooks(hooks.map(|at| (at, no as *const ())), || {
        replay_profile(pages, false, None);
        let mut before = *pages;
        before[image::SIZE - 4..].copy_from_slice(b"tail");
        let previous = replay_profile(&before, true, None);
        assert_ne!(before, previous);
        assert_eq!(&previous[image::SIZE - 4..], b"tail");
        in_place::exercise(&before, &previous);
        volume::exercise(&before, &previous);
        malformed::exercise(&previous);
        #[cfg(feature = "bazecor-template")]
        {
            let template = include_str!(concat!(env!("OUT_DIR"), "/public-template.txt"));
            assert_eq!(template.lines().count(), 30);
            for base in [pages, &previous] {
                replay_profile(base, false, Some(template));
            }
            print(b"seal matched 60 template edits and 172 readbacks\n\0");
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
fn replay_profile(
    pages: &[u8; image::SIZE],
    reverse: bool,
    template: Option<&str>,
) -> [u8; image::SIZE] {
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
        let mut last = None;
        let writing = matches!(phase, Phase::Write);
        let supplied = template.filter(|_| writing);
        for step in 0..if supplied.is_some() { 30 } else { 43 } {
            let (name, input) = if let Some(lines) = supplied {
                let (name, args) = lines.lines().nth(step).unwrap().split_once(' ').unwrap();
                (name, args.as_bytes())
            } else {
                let name = image::backup_commands()
                    .nth(if reverse { 42 - step } else { step })
                    .unwrap();
                let len = if writing {
                    fixture::input(name, &mut args)
                } else {
                    0
                };
                (name, &args[..len])
            };
            let mut buf = [0; 32];
            buf[..name.len()].copy_from_slice(name.as_bytes());
            let cmd = core::ffi::CStr::from_bytes_until_nul(&buf).unwrap();
            let now = start.wrapping_add(step as u32);
            if writing {
                eeprom::set_time(now);
                if name != "wireless.rf.channelHop" {
                    last = Some(now);
                }
            }
            put(header::MOVED, 255);
            compare(&mut rust, cmd, input);
            if writing {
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
        if writing {
            let last = last.unwrap();
            eeprom::set_time(last.wrapping_add(20));
            compare(&mut rust, c"led.mode", b"0");
            compare(&mut rust, c"led.mode", b"");
            assert_eq!(get(MODE), 0);
            assert!(!store.capture(&mut rust, last.wrapping_add(20)).unwrap());
            eeprom::check(&store);
            assert_eq!(store.timer_start(), Some(last));
            eeprom::poll_upload(&mut store, last.wrapping_add(1000));
            assert_eq!(store.pages(), pages);
            eeprom::poll_upload(&mut store, last.wrapping_add(1001));
            assert_eq!(store.pages(), store.buffer());
        }
    }
    *store.pages()
}
