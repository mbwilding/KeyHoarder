use super::{Traffic, line};

pub(super) const TURNS: usize = 170 + 85 + 259 + 130;
pub(super) const CYCLES: usize = TURNS / 28;

#[derive(Clone, Copy)]
pub(super) struct Bindings {
    pub superkey: bool,
    pub combo: bool,
}

pub(super) fn matrix(step: usize) -> usize {
    if step >= CYCLES * 14 {
        return 0;
    }
    match step % 14 {
        0..=3 | 11 => 1,
        4..=10 => 2,
        _ => 0,
    }
}

impl Bindings {
    pub(super) fn configure(self, setup: &mut impl FnMut(&'static [u8])) {
        const PLAIN: &[u8] = b"keymap.custom 100";
        const SUPER: &[u8] = b"keymap.custom 53980";
        static KEYS: [u8; PLAIN.len() + 799 * 4 + 1] = line(PLAIN, b" 102");
        static ROLES: [u8; SUPER.len() + 799 * 4 + 1] = line(SUPER, b" 102");
        const CHORDS: &[u8] =
            b"combos.map 2 1 15 255 255 255 255 0 1 101 1 15 2 255 255 255 0 1 103";
        static COMBOS: [u8; CHORDS.len() + 270 * 2 + 1] = line(CHORDS, b" 0");
        setup(if self.superkey { &ROLES } else { &KEYS });
        setup(b"keymap.onlyCustom 1\n");
        if self.superkey {
            setup(b"superkeys.map 104 100 1 1 1 0\n");
            setup(b"superkeys.holdstart 2\n");
        }
        if self.combo {
            setup(b"combos.idleTime 0\n");
            setup(b"combos.window 5\n");
            setup(&COMBOS);
        }
    }

    pub(super) fn reports_per_cycle(self) -> usize {
        if self.combo { 4 } else { 6 }
    }

    pub(super) fn observe(self, traffic: &Traffic, odd_report: bool) -> impl FnMut(usize) {
        let mut count = traffic.reports.get();
        assert_eq!(count, 4);
        let phase = usize::from(odd_report);
        let first = if self.superkey { 6 + phase } else { 2 };
        move |turn| {
            if traffic.reports.get() == count {
                return;
            }
            // Both halves press usage 102 unless the combo consumes the pair.
            let reports: &[(usize, u8)] = if self.combo {
                &[(first, 0x10), (20 + phase, 0x30), (24, 0x10), (26, 0)]
            } else {
                &[
                    (first, 0x10),
                    (10, 0x50),
                    (11, 0x10),
                    (12, 0x50),
                    (24, 0x10),
                    (26, 0),
                ]
            };
            let len = reports.len();
            let (offset, keys) = reports[(count - 4) % len];
            assert_eq!(turn, (count - 4) / len * 28 + offset);
            let mut expected = [0; 30];
            expected[0] = 1;
            expected[2 + 100 / 8] = keys;
            count += 1;
            assert_eq!(traffic.reports.get(), count);
            assert_eq!(traffic.keyboard.get(), expected);
        }
    }
}
