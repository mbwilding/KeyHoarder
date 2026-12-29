#![no_std]
#![forbid(unsafe_code)]

pub mod battery;
pub mod link;

use split_matrix::{Columns, Half, Split};
pub type Rows = [u8; 4];
pub const LINK_TIMEOUT_MS: u32 = 60;

pub struct Matrix<C: Columns> {
    split: Split<4, C>,
    last: u32,
    remote: Option<battery::Battery>,
}

impl<C: Columns> Default for Matrix<C> {
    fn default() -> Self {
        Self {
            split: Split::default(),
            last: 0,
            remote: None,
        }
    }
}

impl<C: Columns> Matrix<C> {
    pub fn receive(&mut self, now: u32, rows: Rows) {
        self.split.update(Half::Right, rows);
        self.last = now;
    }

    pub fn receive_remote(&mut self, now: u32, (rows, power): (Rows, battery::Battery)) {
        self.receive(now, rows);
        self.remote = Some(power);
    }

    pub fn telemetry(
        &self,
        local: battery::Battery,
        link: keyboard_links::Link,
    ) -> keyboard_links::Telemetry {
        keyboard_links::Telemetry {
            left: local.info(link),
            right: self
                .remote
                .map(|b| b.info(keyboard_links::Link::Radio))
                .unwrap_or_default(),
        }
    }

    pub fn sample(&mut self, now: u32, left: Rows) -> [u16; 4] {
        self.split.update(Half::Left, left);
        if now.wrapping_sub(self.last) >= LINK_TIMEOUT_MS {
            self.split.release(Half::Right);
            self.remote = None;
        }
        self.split.rows()
    }
}
