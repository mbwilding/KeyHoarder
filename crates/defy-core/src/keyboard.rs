use crate::{
    Matrix,
    layout::{Action, Layer},
};
use defy_protocol::ROWS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Keyboard([u8; 30]),
    Consumer([u8; 9]),
    NextEffect,
}

#[derive(Default)]
pub struct Keyboard {
    layer: Layer,
    previous: [u16; ROWS],
    held: [[Action; 16]; ROWS],
    keys: [u8; 29],
    consumer: [u16; 4],
}

impl Keyboard {
    pub fn set_layer(&mut self, layer: Layer) {
        self.layer = layer;
    }

    pub fn layer(&self) -> Layer {
        self.layer
    }

    pub fn scan(&mut self, matrix: &Matrix, emit: impl FnMut(Output)) {
        self.scan_rows(matrix.rows(), || {}, emit);
    }

    /// Service other work every 16 held positions without splitting a matrix report.
    pub fn scan_rows(
        &mut self,
        rows: [u16; ROWS],
        mut service: impl FnMut(),
        mut emit: impl FnMut(Output),
    ) {
        let mut keys = [0; 29];
        let mut consumer = [0; 4];
        let mut media = consumer.iter_mut();
        let mut processed = 0;
        for (row, mut bits) in rows.into_iter().enumerate() {
            while bits != 0 {
                let column = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let action = &mut self.held[row][column];
                let mask = 1 << column;
                if self.previous[row] & mask == 0 {
                    *action = self.layer.action(row, column);
                    match *action {
                        Action::Qwerty => self.layer = Layer::Qwerty,
                        Action::NextEffect => emit(Output::NextEffect),
                        _ => {}
                    }
                }
                match *action {
                    Action::Key(code @ 0xe0..=0xe7) => keys[0] |= 1 << (code - 0xe0),
                    Action::Key(code @ 4..=0xdd) => {
                        keys[1 + usize::from(code / 8)] |= 1 << (code % 8)
                    }
                    Action::Consumer(code) => {
                        if let Some(slot) = media.next() {
                            *slot = code;
                        }
                    }
                    _ => {}
                }
                processed += 1;
                if processed == 16 {
                    service();
                    processed = 0;
                }
            }
        }
        self.previous = rows;

        if self.keys[0] != keys[0] {
            // Release old usages before changing modifiers, then add new usages.
            let mut retained = self.keys;
            for (old, new) in retained[1..].iter_mut().zip(&keys[1..]) {
                *old &= new;
            }
            self.update_keys(retained, &mut emit);
            retained[0] = keys[0];
            self.update_keys(retained, &mut emit);
        }
        self.update_keys(keys, &mut emit);
        if self.consumer != consumer {
            self.consumer = consumer;
            emit(self.consumer_report());
        }
    }

    pub fn reconnect(&mut self, mut emit: impl FnMut(Output)) {
        self.keys = [0; 29];
        self.consumer = [0; 4];
        emit(self.keyboard_report());
        emit(self.consumer_report());
    }

    fn update_keys(&mut self, keys: [u8; 29], emit: &mut impl FnMut(Output)) {
        if keys != self.keys {
            self.keys = keys;
            emit(self.keyboard_report());
        }
    }

    fn keyboard_report(&self) -> Output {
        let mut bytes = [0; 30];
        bytes[0] = 1;
        bytes[1..].copy_from_slice(&self.keys);
        Output::Keyboard(bytes)
    }

    fn consumer_report(&self) -> Output {
        let mut bytes = [0; 9];
        bytes[0] = 3;
        for (pair, code) in bytes[1..]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(self.consumer)
        {
            *pair = code.to_le_bytes();
        }
        Output::Consumer(bytes)
    }
}
