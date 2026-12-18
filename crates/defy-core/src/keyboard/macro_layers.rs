use super::{Keyboard, Keymap, LAYERS, LayerAction, Output, ROWS, first_column};

#[derive(Default)]
pub(super) struct Temporary {
    pub(super) added: u32,
    popped: [u8; LAYERS],
    count: usize,
}

impl Temporary {
    pub(super) fn clear(&mut self) {
        self.added = 0;
        self.count = 0;
    }

    pub(super) fn reactivated(&mut self, layer: u8) {
        if self.count != 0
            && let Some(index) = self.popped[..self.count].iter().position(|&l| l == layer)
        {
            self.popped.copy_within(index + 1..self.count, index);
            self.count -= 1;
        }
    }
}

impl Keymap {
    pub(super) fn inject_layer(
        &mut self,
        action: LayerAction,
        pressed: bool,
        emit: &mut impl FnMut(Output),
    ) -> bool {
        let prior = self.active;
        let top = self.top();
        let added = self.temporary.added;
        if matches!(action, LayerAction::Previous) && !pressed {
            self.temporary.count = self.temporary.count.saturating_sub(1);
        }
        self.layer_edge(action, pressed, &mut |out| match out {
            Output::Lens([0xaa, 2, layer]) => emit(Output::MacroLayer(layer)),
            other => emit(other),
        });
        let removed = prior & !self.active;
        match (action, pressed) {
            (LayerAction::Shift(_) | LayerAction::Next, true) => {
                self.temporary.added |= self.active & !prior
            }
            (LayerAction::Previous, true) if removed & !added != 0 => {
                self.temporary.popped[self.temporary.count] = top;
                self.temporary.count += 1;
            }
            _ => {}
        }
        removed != 0
    }

    pub(super) fn cancel_layers(&mut self, emit: &mut impl FnMut(Output)) {
        while self.temporary.added != 0 {
            let layer = self.temporary.added.trailing_zeros() as u8;
            self.deactivate(layer, emit);
        }
        while self.temporary.count != 0 {
            self.temporary.count -= 1;
            self.activate(self.temporary.popped[self.temporary.count], emit);
        }
    }
}

impl Keyboard {
    pub(crate) fn cancel_macro_layers(&mut self, emit: &mut impl FnMut(Output)) {
        self.map.cancel_layers(emit);
    }

    pub(super) fn restore_held_layers(
        &mut self,
        rows: &[u16; ROWS],
        service: &mut impl FnMut(),
        emit: &mut impl FnMut(Output),
    ) {
        self.restore_layers = false;
        for (row, down) in rows.iter().enumerate() {
            let mut held = self.momentary[row] & down;
            if held != 0 {
                service();
            }
            while held != 0 {
                let col = first_column(held);
                held &= !(1 << col);
                if let Some(LayerAction::Shift(layer)) = LayerAction::decode(self.held[row][col]) {
                    self.map.activate(layer, emit);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec::Vec;

    fn stock(order: &mut Vec<u8>, limit: u8, operand: u8, down: bool) -> bool {
        let current = *order.last().unwrap();
        let target = match (operand, down) {
            (0..42 | 84.., false) => return false,
            (84.., true) => {
                order.clear();
                let target = operand - 84;
                order.push(if target < limit { target } else { 0 });
                return true;
            }
            (75, true) | (76, false) => {
                order.pop();
                return true;
            }
            (75, false) | (76, true) => current + 1,
            (42..84, false) => {
                let count = order.len();
                order.retain(|&layer| layer != operand - 42);
                return order.len() != count;
            }
            (42..84, true) => operand - 42,
            (1..42, true) if order.contains(&operand) => {
                order.retain(|&layer| layer != operand);
                return true;
            }
            _ => operand,
        };
        if target >= limit || order.contains(&target) {
            return false;
        }
        order.push(target);
        true
    }

    #[test]
    fn all_layer_operands_follow_the_stock_activation_order() {
        for limit in [10, 12] {
            for top in 0..limit {
                for operand in 0..=255 {
                    for down in [false, true] {
                        let mut map = Keymap {
                            only_custom: limit == 10,
                            ..Keymap::default()
                        };
                        map.activate(top, &mut |_| {});
                        let mut order = map.order[..map.count].to_vec();
                        let notify = stock(&mut order, limit, operand, down);
                        let mut actual = None;
                        let action =
                            LayerAction::decode(u16::from_be_bytes([0x44, operand])).unwrap();
                        map.inject_layer(action, down, &mut |out| {
                            assert!(actual.replace(out).is_none())
                        });
                        let expected = order.last().copied().unwrap_or(0);
                        assert_eq!(actual, notify.then_some(Output::MacroLayer(expected)));
                        assert_eq!(&map.order[..map.count], order);
                        assert_eq!(
                            map.active,
                            order.iter().fold(0, |bits, layer| bits | 1 << layer)
                        );
                    }
                }
            }
        }
    }
}
