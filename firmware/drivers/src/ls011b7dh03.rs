//! Sharp memory LCD. Send bytes least significant bit first with active high chip select.

pub const WIDTH: usize = 160;
pub const HEIGHT: usize = 68;
const STRIDE: usize = WIDTH / 8;
const WRITE: u8 = 1;
const VCOM: u8 = 2;
const CLEAR: u8 = 4;

#[derive(Clone, PartialEq, Eq)]
pub struct Frame([[u8; STRIDE]; HEIGHT]);

impl Frame {
    pub const WHITE: Self = Self([[0xff; STRIDE]; HEIGHT]);

    pub fn invert(&mut self) {
        for byte in self.0.as_flattened_mut() {
            *byte = !*byte;
        }
    }

    pub fn pixel(&mut self, x: usize, y: usize, white: bool) {
        let byte = &mut self.0[y][x / 8];
        let mask = 1 << (x % 8);
        if white {
            *byte |= mask;
        } else {
            *byte &= !mask;
        }
    }

    pub fn white(&self, x: usize, y: usize) -> bool {
        self.0[y][x / 8] & (1 << (x % 8)) != 0
    }
}

pub struct Panel {
    sent: Frame,
    packet: [u8; 2 + HEIGHT * (STRIDE + 2)],
    phase: u8,
    full_refresh: bool,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            sent: Frame::WHITE,
            packet: [0; 2 + HEIGHT * (STRIDE + 2)],
            phase: 0,
            full_refresh: true,
        }
    }
}

impl Panel {
    pub fn clear(&mut self) -> &[u8] {
        self.phase ^= VCOM;
        self.full_refresh = true;
        self.packet[..2].copy_from_slice(&[CLEAR | self.phase, 0]);
        &self.packet[..2]
    }

    /// Call once per inversion interval, including when there are no changes.
    pub fn update(&mut self, frame: &Frame) -> &[u8] {
        self.phase ^= VCOM;
        let mut end = 1;
        for (row, (previous, next)) in self.sent.0.iter_mut().zip(&frame.0).enumerate() {
            if self.full_refresh || previous != next {
                self.packet[end] = (row + 1) as u8;
                self.packet[end + 1..end + 1 + STRIDE].copy_from_slice(next);
                self.packet[end + 1 + STRIDE] = 0;
                end += STRIDE + 2;
                *previous = *next;
            }
        }
        self.full_refresh = false;
        self.packet[0] = self.phase | if end > 1 { WRITE } else { 0 };
        self.packet[end] = 0;
        &self.packet[..=end]
    }

    pub fn invalidate(&mut self) {
        self.full_refresh = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_frame_has_line_addresses_and_trailing_clocks() {
        let mut panel = Panel::default();
        assert_eq!(panel.clear(), [6, 0]);
        let data = panel.update(&Frame::WHITE);
        assert_eq!(data.len(), 1498);
        assert_eq!(data[0], 1);
        assert_eq!(data[1497], 0);
        for (n, row) in data[1..1497].as_chunks::<22>().0.iter().enumerate() {
            assert_eq!(row[0], n as u8 + 1);
            assert_eq!(row[1..21], [255; 20]);
            assert_eq!(row[21], 0);
        }
    }

    #[test]
    fn static_image_only_switches_polarity_until_invalidated() {
        let mut panel = Panel::default();
        panel.update(&Frame::WHITE);
        for _ in 0..70 {
            assert_eq!(panel.update(&Frame::WHITE), [0, 0]);
            assert_eq!(panel.update(&Frame::WHITE), [VCOM, 0]);
        }
        panel.invalidate();
        assert_eq!(panel.update(&Frame::WHITE).len(), 1498);
        assert_eq!(panel.update(&Frame::WHITE), [VCOM, 0]);
    }

    #[test]
    fn changed_lines_are_sent_immediately_and_only_once() {
        let mut panel = Panel::default();
        let mut image = Frame::WHITE;
        panel.update(&image);
        image.pixel(0, 0, false);
        image.pixel(159, 67, false);
        let data = panel.update(&image);
        assert_eq!(data.len(), 46);
        assert_eq!(&data[..3], [1, 1, 0xfe]);
        assert_eq!(&data[22..24], [0, 68]);
        assert_eq!(&data[43..], [0x7f, 0, 0]);
        assert_eq!(panel.update(&image), [VCOM, 0]);
        image.pixel(0, 0, true);
        let data = panel.update(&image);
        assert_eq!(data.len(), 24);
        assert_eq!(&data[..3], [WRITE, 1, 0xff]);
        panel.invalidate();
        assert_eq!(panel.update(&image).len(), 1498);
    }
}
