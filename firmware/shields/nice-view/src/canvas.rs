use super::Frame;

pub struct Canvas<'a>(pub &'a mut Frame);

impl Canvas<'_> {
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, white: bool) {
        for x in x..x + w {
            for y in y..y + h {
                self.0.pixel(159 - y, x, white);
            }
        }
    }

    pub fn rule(&mut self, y: usize) {
        self.rect(2, y, 64, 1, false);
    }

    pub fn text(&mut self, x: usize, y: usize, text: &[u8], scale: usize, white: bool) {
        for (i, &ch) in text.iter().enumerate() {
            for (col, bits) in glyph(ch).into_iter().enumerate() {
                for row in 0..7 {
                    if bits & (1 << row) != 0 {
                        self.rect(
                            x + (i * 6 + col) * scale,
                            y + row * scale,
                            scale,
                            scale,
                            white,
                        );
                    }
                }
            }
        }
    }

    pub fn centre(&mut self, y: usize, text: &[u8], scale: usize) {
        let width = (text.len() * 6 - 1) * scale;
        self.text((68 - width) / 2, y, text, scale, false);
    }

    pub fn header(&mut self, title: &[u8]) {
        self.rect(0, 0, 68, 16, false);
        self.text((69 - 6 * title.len()) / 2, 4, title, 1, true);
    }

    pub fn bluetooth(&mut self, slot: u8, rssi_dbm: Option<i8>) {
        let title = [b'B', b'T', b' ', b'1' + slot];
        let Some(dbm) = rssi_dbm else {
            return self.header(&title);
        };
        let bars = match dbm {
            -55.. => 5,
            -65.. => 4,
            -75.. => 3,
            -85.. => 2,
            _ => 1,
        };
        self.rect(0, 0, 68, 16, false);
        self.text(6, 4, &title, 1, true);
        for i in 0..5 {
            let height = if i < bars { 2 * (i + 1) } else { 1 };
            self.rect(38 + 5 * i, 13 - height, 3, height, true);
        }
    }

    pub fn number(&mut self, y: usize, value: u8, scale: usize, percent: bool) {
        let digits = [
            b'0' + value / 100,
            b'0' + value / 10 % 10,
            b'0' + value % 10,
            b'%',
        ];
        let start = usize::from(value < 100) + usize::from(value < 10);
        self.centre(y, &digits[start..3 + usize::from(percent)], scale);
    }

    pub fn layer_name(&mut self, name: &[u8; keyboard_links::LAYER_NAME_BYTES]) {
        let name = core::str::from_utf8(name)
            .unwrap_or_default()
            .trim_end_matches('\0')
            .trim();
        let mut text = [0; keyboard_links::LAYER_NAME_BYTES];
        let mut length = 0;
        for ch in name.chars() {
            text[length] = if ch.is_ascii() { ch as u8 } else { b'?' };
            length += 1;
        }
        let label = &text[..length];
        match length {
            0 => (),
            1..=5 => self.centre(91, label, 2),
            6..=11 => self.centre(94, label, 1),
            _ => {
                self.centre(89, &label[..6], 1);
                self.centre(100, &label[6..], 1);
            }
        }
    }

    pub fn badge(&mut self, x: usize, y: usize, label: &[u8], on: bool) {
        if on {
            self.rect(x, y, 22, 13, false);
        }
        self.text(x + (23 - 6 * label.len()) / 2, y + 3, label, 1, on);
    }

    pub fn battery(&mut self, y: usize, side: u8, connected: bool, level: Option<u8>) {
        self.text(2, y + 1, &[side], 1, false);
        if !connected {
            self.text(14, y + 1, b"NO LINK", 1, false);
            return;
        }
        self.rect(12, y, 24, 10, false);
        self.rect(13, y + 1, 22, 8, true);
        self.rect(36, y + 3, 2, 4, false);
        if let Some(level) = level {
            let level = level.min(100);
            self.rect(14, y + 2, usize::from(level).div_ceil(5), 6, false);
            let text = [
                if level == 100 { b'1' } else { b' ' },
                if level < 10 {
                    b' '
                } else {
                    b'0' + level / 10 % 10
                },
                b'0' + level % 10,
                b'%',
            ];
            self.text(43, y + 1, &text, 1, false);
        } else {
            self.text(49, y + 1, b"--", 1, false);
        }
    }

    pub fn radio(&mut self, y: usize, bars: u8) {
        for (i, h) in [5, 10, 15, 20, 25].into_iter().enumerate() {
            let x = 10 + i * 10;
            self.rect(x, y + 25 - h, 7, h, false);
            if i >= usize::from(bars) {
                self.rect(x + 1, y + 26 - h, 5, h - 2, true);
            }
        }
    }
}

fn glyph(ch: u8) -> [u8; 5] {
    match ch {
        b'0' => [62, 81, 73, 69, 62],
        b'1' => [0, 66, 127, 64, 0],
        b'2' => [98, 81, 73, 73, 70],
        b'3' => [34, 65, 73, 73, 54],
        b'4' => [24, 20, 18, 127, 16],
        b'5' => [39, 69, 69, 69, 57],
        b'6' => [62, 73, 73, 73, 50],
        b'7' => [1, 113, 9, 5, 3],
        b'8' => [54, 73, 73, 73, 54],
        b'9' => [38, 73, 73, 73, 62],
        b'A' => [126, 9, 9, 9, 126],
        b'B' => [127, 73, 73, 73, 54],
        b'C' => [62, 65, 65, 65, 34],
        b'D' => [127, 65, 65, 65, 62],
        b'E' => [127, 73, 73, 73, 65],
        b'F' => [127, 9, 9, 9, 1],
        b'G' => [62, 65, 73, 73, 58],
        b'H' => [127, 8, 8, 8, 127],
        b'I' => [0, 65, 127, 65, 0],
        b'J' => [32, 64, 65, 63, 1],
        b'K' => [127, 8, 20, 34, 65],
        b'L' => [127, 64, 64, 64, 64],
        b'M' => [127, 2, 12, 2, 127],
        b'N' => [127, 4, 8, 16, 127],
        b'O' => [62, 65, 65, 65, 62],
        b'P' => [127, 9, 9, 9, 6],
        b'Q' => [62, 65, 81, 33, 94],
        b'R' => [127, 9, 25, 41, 70],
        b'S' => [38, 73, 73, 73, 50],
        b'T' => [1, 1, 127, 1, 1],
        b'U' => [63, 64, 64, 64, 63],
        b'V' => [15, 48, 64, 48, 15],
        b'W' => [63, 64, 56, 64, 63],
        b'X' => [99, 20, 8, 20, 99],
        b'Y' => [3, 4, 120, 4, 3],
        b'Z' => [97, 81, 73, 69, 67],
        b'a' => [32, 84, 84, 84, 120],
        b'b' => [127, 72, 68, 68, 56],
        b'c' => [56, 68, 68, 68, 32],
        b'd' => [56, 68, 68, 72, 127],
        b'e' => [56, 84, 84, 84, 24],
        b'f' => [8, 126, 9, 1, 2],
        b'g' => [12, 82, 82, 82, 62],
        b'h' => [127, 8, 4, 4, 120],
        b'i' => [0, 68, 125, 64, 0],
        b'j' => [32, 64, 68, 61, 0],
        b'k' => [127, 16, 40, 68, 0],
        b'l' => [0, 65, 127, 64, 0],
        b'm' => [124, 4, 120, 4, 120],
        b'n' => [124, 8, 4, 4, 120],
        b'o' => [56, 68, 68, 68, 56],
        b'p' => [126, 18, 18, 18, 12],
        b'q' => [12, 18, 18, 20, 126],
        b'r' => [124, 8, 4, 4, 8],
        b's' => [72, 84, 84, 84, 32],
        b't' => [4, 63, 68, 64, 32],
        b'u' => [60, 64, 64, 32, 124],
        b'v' => [28, 32, 64, 32, 28],
        b'w' => [60, 64, 48, 64, 60],
        b'x' => [68, 40, 16, 40, 68],
        b'y' => [12, 80, 80, 80, 60],
        b'z' => [68, 100, 84, 76, 68],
        b' ' => [0; 5],
        b'+' => [8, 8, 62, 8, 8],
        b'&' => [54, 73, 85, 34, 80],
        b'/' => [32, 16, 8, 4, 2],
        b'_' => [64; 5],
        b'-' => [8; 5],
        b'.' => [0, 96, 96, 0, 0],
        b'%' => [67, 35, 8, 98, 97],
        _ => [2, 1, 81, 9, 6],
    }
}

#[test]
fn corne_portrait_corners_map_to_the_mounted_panel() {
    let mut frame = Frame::WHITE;
    Canvas(&mut frame).rect(0, 0, 1, 1, false);
    assert!(!frame.white(159, 0));
    assert!(frame.white(0, 67));
    Canvas(&mut frame).rect(67, 159, 1, 1, false);
    assert!(!frame.white(0, 67));
}
