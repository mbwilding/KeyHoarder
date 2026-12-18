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
        self.layer_edge(action, pressed, emit);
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
