extern crate std;
use super::*;
use crate::{END, image::tests::send};
use journal::{Journal, Progress, Runtime};
use writer::{Completion, Input};

fn seed(timeout: u16) -> [u8; SIZE] {
    let mut data = *Journal::factory().selected();
    data[MOUSE..BATTERY].fill(255);
    data[MOUSE + 9] = 19;
    data[QUKEYS..QUKEYS + 2].copy_from_slice(&timeout.to_le_bytes());
    data[QUKEYS + 3..QUKEYS + 5].fill(255);
    data
}

#[test]
fn strict_boot_matches_two_plugin_passes_for_timing_limits_and_every_affected_high_byte() {
    for timeout in [0u16, 59999, 60000, 60001, 65535]
        .into_iter()
        .chain((235..=255).map(|b| b << 8))
    {
        for flags in 0..8 {
            let mut data = seed(timeout);
            if flags & 1 != 0 {
                data[FADE] = 255;
            }
            if flags & 2 != 0 {
                data[RF_POWER] = 255;
            }
            if flags & 4 != 0 {
                data[ROLES + 4..ROLES + 11].fill(255);
                data[ROLES + 11] = 2;
                data[ROLES + 12..ROLES + 14].fill(0);
            }
            for pass in 0..2 {
                let expected = replay(&data).unwrap();
                let mut journal = Journal::new(data).unwrap();
                let mut runtime = Runtime::default();
                let (focus, _) = runtime.open_with_plugin_defaults(&mut journal).unwrap();
                assert_eq!(focus.image_commit, flags != 0 && pass == 0);
                for &(name, _, _) in FIELDS {
                    assert_eq!(
                        focus.model.settings.value(name),
                        expected.focus.model.settings.value(name),
                        "{name}"
                    );
                }
                save(focus, &mut data).unwrap();
                assert!(
                    data == expected.buffer,
                    "{timeout} flags {flags} pass {pass}"
                );
            }
        }
    }
}

#[test]
fn only_accepted_timing_setters_replace_the_retained_high_byte() {
    for (name, at, _) in TIMINGS {
        for (args, bytes) in [
            ("1 0", [1, 0]),
            ("1", [1, 0]),
            ("9 17", [9, 17]),
            ("4361", [9, 17]),
        ] {
            let mut data = seed(65535);
            let mut journal = Journal::new(data).unwrap();
            let mut runtime = Runtime::default();
            let (focus, mut controller) = runtime.open_with_plugin_defaults(&mut journal).unwrap();
            assert_eq!(controller.poll(&mut Input::Live(focus), 0), Progress::Idle);
            assert_ne!(send(focus, name), END);
            send(focus, &std::format!("{name} 256 0"));
            assert!(!focus.image_commit);
            let mut expected = replay(&data).unwrap().buffer;
            save(focus, &mut data).unwrap();
            assert!(data == expected);
            assert_eq!(send(focus, &std::format!("{name} {args}")), END);
            expected[at..at + 2].copy_from_slice(&bytes);
            save(focus, &mut data).unwrap();
            assert!(data == expected, "{name} {args}");
        }
    }
}

#[test]
fn power_loss_during_repair_and_a_later_two_byte_edit_selects_a_complete_image() {
    let mut old = seed(65535);
    old[FADE] = 255;
    let repaired = replay(&old).unwrap().buffer;
    let mut edited = repaired;
    edited[MOUSE + 1..MOUSE + 3].copy_from_slice(&[1, 0]);
    edited[QUKEYS..QUKEYS + 2].copy_from_slice(&[50, 1]);
    for cut in 1..=136 {
        let mut journal = Journal::new(old).unwrap();
        let mut runtime = Runtime::default();
        let (focus, mut controller) = runtime.open_with_plugin_defaults(&mut journal).unwrap();
        let mut interrupted = false;
        for turn in 0..1200 {
            let now = turn * 1001;
            match controller.poll_deferred(&mut Input::Live(focus), now) {
                Progress::Submitted(ticket) => {
                    if ticket == 1 {
                        assert_eq!(send(focus, "mouse.speedDelay 1 0"), END);
                        assert_eq!(send(focus, "qukeys.holdTimeout 50 1"), END);
                    }
                    if ticket == cut {
                        interrupted = true;
                        break;
                    }
                    assert!(controller.complete(now, ticket, Completion::Success));
                }
                Progress::More | Progress::Wait(_) => (),
                p => panic!("{p:?} before cut {cut}"),
            }
        }
        assert!(interrupted);
        let selected = match cut {
            1..=34 => &old,
            35..=102 => &repaired,
            _ => &edited,
        };
        assert!(journal.selected() == selected, "cut {cut}");
        let expected = replay(selected).unwrap();
        let mut runtime = Runtime::default();
        let (focus, mut controller) = runtime.open_with_plugin_defaults(&mut journal).unwrap();
        for (name, _, _) in TIMINGS {
            assert_eq!(
                focus.model.settings.value(name),
                expected.focus.model.settings.value(name)
            );
        }
        assert!(
            (0..1024).any(|t| controller.poll(&mut Input::Live(focus), t * 1001) == Progress::Idle)
        );
        assert!(!journal.recovering());
        assert!(journal.selected() == &expected.buffer, "restart {cut}");
    }
}
