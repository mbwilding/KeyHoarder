use dygma_protocol::{ROWS, Side};

pub trait Pins {
    fn input_pull_up(&mut self, gpio: u8);
    fn output_high(&mut self, gpio: u8);
    fn set(&mut self, gpio: u8, high: bool);
    fn levels(&self) -> u32;
    fn delay_us(&mut self, us: u32);
}

const SIDE: u8 = 25;
const FIRST_ROW: u8 = 8;

pub struct Matrix<P>(pub(crate) P);

impl<P: Pins> Matrix<P> {
    pub fn initialise(mut pins: P) -> (Self, Side) {
        pins.input_pull_up(SIDE);
        for gpio in 0..FIRST_ROW {
            pins.input_pull_up(gpio);
        }
        for row in 0..ROWS as u8 {
            pins.output_high(FIRST_ROW + row);
        }
        pins.delay_us(2);
        let side = if pins.levels() & (1 << SIDE) == 0 {
            Side::Left
        } else {
            Side::Right
        };
        (Self(pins), side)
    }

    pub fn sample(&mut self) -> [u8; ROWS] {
        core::array::from_fn(|row| {
            let gpio = FIRST_ROW + row as u8;
            self.0.set(gpio, false);
            self.0.delay_us(2);
            let pressed = !self.0.levels() as u8;
            self.0.set(gpio, true);
            self.0.delay_us(2);
            pressed
        })
    }
}
