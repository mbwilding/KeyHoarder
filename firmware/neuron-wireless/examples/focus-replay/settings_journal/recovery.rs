use super::{Arrival, Journal, Runtime, Traffic, Work, wired};
use core::mem::MaybeUninit;

const BRIGHTNESS: usize = 1896;
const PUBLISH: u64 = 71;
const SAVE: u64 = 2 * PUBLISH;

#[inline(never)]
fn restart(runtime: &mut Runtime, journal: &mut Journal, arrival: Arrival, work: Work) {
    *runtime = Runtime::default();
    let (focus, controller) = runtime.open(journal).unwrap();
    wired(focus, controller, arrival, work);
}

fn repair_boundaries(first: u64) -> u64 {
    match first % SAVE {
        71 | 73 | 107 => PUBLISH,
        140 | 141 => 2,
        _ => 0,
    }
}

#[inline(never)]
pub(crate) fn cuts(runtime: &mut Runtime, slot: &mut MaybeUninit<Journal>) {
    assert!(option_env!("DEFY_SETTINGS_LATER").is_some());
    let mut expected = *Journal::factory_in(slot).selected();
    let mut checked = 0;
    let repeated = option_env!("DEFY_SETTINGS_REPEAT").is_some();
    for first in 1..=2 * SAVE {
        let completed = (first + PUBLISH) / SAVE;
        let brightness = [255, 42, 61][completed as usize];
        expected[BRIGHTNESS] = brightness;
        let retirement = repair_boundaries(first);
        let cuts = if repeated { 1..=retirement } else { 0..=0 };
        for second in cuts {
            for arrival in [Arrival::Combined, Arrival::Usb, Arrival::Storage] {
                for ctrl_first in [false, true] {
                    let journal = Journal::factory_in(slot);
                    restart(runtime, journal, arrival, Work::Save(first));
                    assert_eq!(journal.recovering(), first % SAVE >= PUBLISH);
                    assert!(journal.selected() == &expected);
                    let repair = |ctrl_first, cut| Work::Repair {
                        expected: brightness,
                        ctrl_first,
                        cut,
                    };
                    if repeated {
                        restart(runtime, journal, arrival, repair(!ctrl_first, second));
                        assert_eq!(journal.recovering(), second < retirement);
                        assert!(journal.selected() == &expected);
                    }
                    restart(runtime, journal, arrival, repair(ctrl_first, 0));
                    assert!(!journal.recovering());
                    assert!(journal.selected() == &expected);
                    checked += 1;
                }
            }
        }
    }
    crate::memory::print(format_args!("wired recovered {checked} interrupted saves"));
}

#[inline(never)]
pub(super) fn repair(
    storage: &crate::storage::Storage<'_, true>,
    traffic: &Traffic,
    ctrl_first: bool,
    mut turn: impl FnMut(u32, Option<[bool; 2]>),
) {
    traffic.input.set(b"led.brightness\n");
    let mut baseline = 0;
    let mut observed = 0;
    let chords = [
        [true, false],
        [true, true],
        [!ctrl_first, ctrl_first],
        [false, false],
    ];
    for now in 0..512 {
        storage.clock.set(now);
        if now == 8 {
            assert!(traffic.initial_layer.get());
            baseline = traffic.keyboard_reports.get();
            assert!(!traffic.keys_down.get());
        }
        traffic.pause.set(now < 16);
        traffic.blocked.set((8..16).contains(&now));
        let chord =
            ((9..=15).contains(&now) && now % 2 == 1).then(|| chords[(now as usize - 9) / 2]);
        turn(now, chord);
        if storage.interrupted() {
            return;
        }
        if now < 16 {
            assert_eq!(traffic.output_len.get(), 0);
        }
        if now >= 8 && traffic.keyboard_reports.get() != baseline + observed {
            let [ctrl, p] = chords[observed];
            let mut keys = [0u8; 30];
            keys[0] = 1;
            keys[1] = u8::from(ctrl);
            keys[4] = if p { 8 } else { 0 };
            assert_eq!(traffic.keyboard.get(), keys);
            observed += 1;
            assert_eq!(traffic.keyboard_reports.get(), baseline + observed);
        }
        if now >= 32 && storage.idle.get() {
            break;
        }
    }
    assert!(storage.idle.get());
    assert!(!storage.expects_cut());
    assert_eq!(observed, 4);
    assert!(traffic.blocked_polls.get() > 0);
    assert!(!traffic.keys_down.get());
    assert_eq!(
        traffic.output_len.get(),
        traffic.expected_cdc.unwrap().len()
    );
    assert_eq!(traffic.replies.get(), 1);
}
