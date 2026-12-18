use super::Output;

#[derive(Default)]
enum Gesture {
    #[default]
    Idle,
    Down(u32),
    Waiting(u32),
    Active,
}

#[derive(Default)]
pub(super) struct Lens {
    gesture: Gesture,
    simple: [u8; 2],
    playback: u8,
}

impl Lens {
    pub fn due(&self, now: u32) -> bool {
        match self.gesture {
            Gesture::Down(start) => now.wrapping_sub(start) > 200,
            Gesture::Waiting(start) => now.wrapping_sub(start) > 100,
            _ => false,
        }
    }

    pub fn resolve(&mut self, now: u32, emit: &mut impl FnMut(Output)) {
        if self.due(now) {
            let value = if matches!(self.gesture, Gesture::Down(_)) {
                self.gesture = Gesture::Active;
                2
            } else {
                self.gesture = Gesture::Idle;
                1
            };
            emit(Output::Lens([0xaa, 1, value]));
        }
    }

    pub fn macro_edges(&mut self, held: u8, now: u32, emit: &mut impl FnMut(Output)) {
        let mut changed = self.playback ^ held;
        self.playback = held;
        while changed != 0 {
            let index = changed.trailing_zeros() as u16;
            self.edge(54112 + index, held & (1 << index) != 0, now, emit);
            changed &= changed - 1;
        }
    }

    pub fn edge(&mut self, code: u16, pressed: bool, now: u32, emit: &mut impl FnMut(Output)) {
        if let 54113..=54114 = code {
            let index = (code - 54113) as u8;
            let count = &mut self.simple[usize::from(index)];
            if pressed {
                *count += 1;
            } else if *count != 0 {
                *count -= 1;
            } else {
                return;
            }
            emit(Output::Lens([
                0xaa,
                3 + index,
                if pressed { 1 + index } else { 0 },
            ]));
        } else if code == 54112 {
            use Gesture::*;
            match (&self.gesture, pressed) {
                (Idle, true) => self.gesture = Down(now),
                (Down(_), false) => self.gesture = Waiting(now),
                (Waiting(_), true) => {
                    self.gesture = Active;
                    emit(Output::Lens([0xaa, 1, 3]));
                }
                (Active, false) => {
                    self.gesture = Idle;
                    emit(Output::Lens([0xaa, 1, 0]));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Keyboard, MOVE, Output, SHIFT};

    fn keyboard(codes: &[u16]) -> Keyboard {
        let mut keyboard = Keyboard::default();
        let mut map = [u16::MAX; 800];
        map[..codes.len()].copy_from_slice(codes);
        keyboard.configure_keymap(&map, true);
        keyboard
    }

    fn scan(k: &mut Keyboard, now: u32, down: u16, expected: &[[u8; 2]]) {
        k.tick(now);
        let mut reports = expected.iter();
        k.scan_rows(
            [down, 0, 0, 0, 0],
            || {},
            |output| {
                let &[kind, value] = reports.next().expect("unexpected output");
                assert_eq!(output, Output::Lens([0xaa, kind, value]));
            },
        );
        assert!(reports.next().is_none());
    }

    #[test]
    fn strict_timeouts_wrap_and_resolve_after_physical_edges() {
        let mut k = keyboard(&[54112, 54112]);
        scan(&mut k, u32::MAX - 100, 1, &[]);
        scan(&mut k, 99, 1, &[]);
        scan(&mut k, 100, 0, &[]);
        scan(&mut k, 200, 0, &[]);
        scan(&mut k, 201, 2, &[[1, 3]]);
        scan(&mut k, 202, 0, &[[1, 0]]);
        scan(&mut k, 203, 1, &[]);
        scan(&mut k, 403, 1, &[]);
        assert!(k.tick(404));
        scan(&mut k, 404, 1, &[[1, 2]]);
        scan(&mut k, 405, 1, &[]);
        scan(&mut k, 406, 0, &[[1, 0]]);
        scan(&mut k, 407, 1, &[]);
        scan(&mut k, 408, 0, &[]);
        scan(&mut k, 508, 0, &[]);
        assert!(k.tick(509));
        scan(&mut k, 509, 0, &[[1, 1]]);
        assert!(!k.tick(510));
    }

    #[test]
    fn reconnect_forgets_waiting_taps_and_unreleased_simple_keys() {
        let mut k = keyboard(&[54112, 54113, 54114]);
        scan(&mut k, 0, 7, &[[3, 1], [4, 2]]);
        scan(&mut k, 10, 6, &[]);
        k.reconnect(|_| {});
        scan(&mut k, 500, 0, &[]);
        scan(&mut k, 501, 6, &[[3, 1], [4, 2]]);
        scan(&mut k, 502, 0, &[[3, 0], [4, 0]]);
    }

    #[test]
    fn layer_order_survives_shared_shifts_and_removing_a_lower_layer() {
        let mut k = keyboard(&[SHIFT + 3, SHIFT + 3, SHIFT + 1, MOVE]);
        scan(&mut k, 0, 1, &[[2, 3]]);
        scan(&mut k, 1, 3, &[]);
        scan(&mut k, 2, 7, &[[2, 1]]);
        scan(&mut k, 3, 6, &[]);
        scan(&mut k, 4, 4, &[[2, 1]]);
        scan(&mut k, 5, 0, &[[2, 0]]);
        scan(&mut k, 6, 8, &[[2, 0]]);
    }

    #[test]
    fn superkey_tap_and_hold_emit_balanced_events() {
        let mut k = keyboard(&[53980]);
        let mut map = [u16::MAX; 774];
        map[..5].copy_from_slice(&[54113, 54114, 1, 1, 1]);
        k.roles.set_map(&map);
        scan(&mut k, 0, 1, &[]);
        scan(&mut k, 1, 0, &[[3, 1], [3, 0]]);
        scan(&mut k, 100, 1, &[]);
        scan(&mut k, 400, 1, &[[4, 2]]);
        scan(&mut k, 401, 0, &[[4, 0]]);
    }

    #[test]
    fn explicit_macro_edges_reach_lens_and_replacement_releases_holds() {
        let mut k = keyboard(&[]);
        let mut program = [0; 2048];
        let [high, low] = 54114u16.to_be_bytes();
        program[..8].copy_from_slice(&[9, 3, high, low, 2, 0, 10, 0]);
        k.playback.replace(&program);
        k.playback.start(0, 0);
        scan(&mut k, 0, 0, &[[4, 2]]);
        scan(&mut k, 1, 0, &[]);
        k.playback.replace(&[0; 2048]);
        assert!(k.tick(2));
        scan(&mut k, 2, 0, &[[4, 0]]);
    }
}
