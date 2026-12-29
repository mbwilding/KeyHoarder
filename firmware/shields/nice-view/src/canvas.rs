use super::{Frame, Kind, View, Widget};
use keyboard_links::Host;

pub struct Canvas<'a>(pub &'a mut Frame);

impl Canvas<'_> {
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, white: bool) {
        for x in x..x + w {
            for y in y..y + h {
                self.0.pixel(159 - y, x, white);
            }
        }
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

    #[cfg(test)]
    pub fn centre(&mut self, y: usize, text: &[u8], scale: usize) {
        let width = (text.len() * 6 - 1) * scale;
        self.text((68 - width) / 2, y, text, scale, false);
    }

    fn header_at(&mut self, y: usize, title: &[u8]) {
        self.rect(0, y, 68, 16, false);
        self.text((69 - 6 * title.len()) / 2, y + 4, title, 1, true);
    }

    fn bars(&mut self, w: Widget, bars: u8) {
        let (width, height) = w.size();
        let mut rect = self.scaled(w.x, w.y, width, height, 23, 10);
        for i in 0..5 {
            let h = if i < usize::from(bars) {
                2 * (i + 1)
            } else {
                1
            };
            rect(5 * i, 10 - h, 3, h, false);
        }
    }

    fn scaled(
        &mut self,
        x: u8,
        y: u8,
        width: u8,
        height: u8,
        base_w: usize,
        base_h: usize,
    ) -> impl FnMut(usize, usize, usize, usize, bool) + '_ {
        let sx = move |v| (v * usize::from(width) + base_w / 2) / base_w;
        let sy = move |v| (v * usize::from(height) + base_h / 2) / base_h;
        move |left, top, w, h, white| {
            let (dx, dy) = (sx(left), sy(top));
            self.rect(
                usize::from(x) + dx,
                usize::from(y) + dy,
                sx(left + w) - dx,
                sy(top + h) - dy,
                white,
            );
        }
    }

    pub fn shape(&mut self, w: Widget) {
        let (width, height) = w.size();
        for row in 0..height {
            for col in 0..width {
                if w.kind != Kind::Outline
                    || row == 0
                    || col == 0
                    || col + 1 == width
                    || row + 1 == height
                {
                    let x = usize::from(w.x + col);
                    let y = 159 - usize::from(w.y + row);
                    self.0.pixel(y, x, !self.0.white(y, x));
                }
            }
        }
    }

    fn label(&mut self, w: Widget, text: &[u8]) {
        if text.is_empty() {
            return;
        }
        let (width, height) = w.size();
        let scale = match w.scale {
            0 if text.len() <= 5 => 2,
            0 => 1,
            s => usize::from(s),
        };
        let columns = (usize::from(width) / scale + 1) / 6;
        let rows = text.len().div_ceil(columns);
        let columns = text.len().div_ceil(rows);
        let row_height = 7 * scale + if w.scale == 0 { 4 } else { 2 };
        let start =
            usize::from(w.y) + (usize::from(height) - (rows - 1) * row_height - 7 * scale) / 2;
        for (i, line) in text.chunks(columns).enumerate() {
            let x = usize::from(w.x) + (usize::from(width) - (line.len() * 6 - 1) * scale) / 2;
            self.text(x, start + i * row_height, line, scale, false);
        }
    }

    fn layer_name(&mut self, w: Widget, name: &[u8; keyboard_links::LAYER_NAME_BYTES]) {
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
        self.label(w, &text[..length]);
    }

    fn percentage(&mut self, w: Widget, level: Option<u8>) {
        if let Some(value) = level {
            let n = value.min(100);
            self.label(
                w,
                &[
                    if n == 100 { b'1' } else { b' ' },
                    if n < 10 { b' ' } else { b'0' + n / 10 % 10 },
                    b'0' + n % 10,
                    b'%',
                ],
            );
        } else {
            self.label(w, b" --%");
        }
    }

    fn voltage(&mut self, w: Widget, mv: u16) {
        if mv == 0 {
            return self.label(w, b"-.--V");
        }
        let digit = |n| b'0' + ((mv / n) % 10u16) as u8;
        self.label(w, &[digit(1000), b'.', digit(100), digit(10), b'V']);
    }

    pub fn widget(&mut self, w: Widget, view: View, phase: (u8, u8), media: &super::Media) {
        use Kind::*;
        let (x, y) = (usize::from(w.x), usize::from(w.y));
        let (status, level, mv, usb, signal) = match view {
            View::Host(st) | View::Wireless { status: st, .. } => {
                let usb = match view {
                    View::Wireless { usb, .. } => usb,
                    _ => st.host == Host::Usb,
                };
                (
                    Some(st),
                    st.halves.left.level,
                    st.halves.left.millivolts,
                    usb,
                    None,
                )
            }
            View::Right {
                signal_percent,
                level,
                millivolts,
                usb,
            } => (None, level, millivolts, usb, signal_percent),
            _ => (None, None, 0, false, None),
        };
        let slot = if let Some(st) = status
            && let Host::Bluetooth { slot, .. } = st.host
        {
            slot
        } else {
            0
        };
        let bt = [b'B', b'T', b' ', b'1' + slot.min(4)];
        let connection: &[u8] = match status.map(|st| st.host) {
            None => b"LINK",
            Some(Host::Usb) => b"USB",
            Some(Host::Bluetooth { .. }) => &bt,
        };
        let bars = match status {
            None => signal.map(|n| n.min(100).div_ceil(20)),
            Some(st) if st.online => match st.host {
                Host::Bluetooth { rssi_dbm, .. } => rssi_dbm.map(|dbm| match dbm {
                    -55.. => 5,
                    -65.. => 4,
                    -75.. => 3,
                    -85.. => 2,
                    _ => 1,
                }),
                _ => None,
            },
            _ => None,
        };
        match w.kind {
            SlotState => {
                let View::Slots(slots) = view else { return };
                let label: &[u8] = if slots[usize::from(w.slot - 1)] {
                    b"SAVED"
                } else {
                    b"FREE"
                };
                self.text(x, y, label, w.scale.into(), false);
            }
            Radio => {
                let (width, height) = w.size();
                let mut rect = self.scaled(w.x, w.y, width, height, 47, 25);
                for i in 0..5 {
                    let h = 5 * (i + 1);
                    rect(i * 10, 25 - h, 7, h, false);
                    if !matches!(view, View::Starting) {
                        rect(i * 10 + 1, 26 - h, 5, h - 2, true);
                    }
                }
            }
            Header => {
                if let Some(n) = bars {
                    self.text(6, y + 4, connection, 1, false);
                    self.bars(Bars.widget(38, w.y + 3, 1), n);
                    self.shape(Rectangle.widget(0, w.y, 1));
                } else {
                    self.header_at(y, connection);
                }
            }
            Connection => self.label(w, connection),
            Bars => {
                if let Some(n) = bars {
                    self.bars(w, n)
                }
            }
            Text => self.label(w, w.caption()),
            Status => self.label(
                w,
                match view {
                    View::Right { .. } if signal.is_none() => b"NO LINK",
                    View::Right { .. } => b"CONNECTED",
                    _ if status.is_some_and(|st| st.online) => b"CONNECTED",
                    View::Wireless { active: false, .. } => b"OFFLINE",
                    View::Wireless { saved: true, .. } => b"CONNECTING",
                    View::Wireless { .. } => b"PAIRING",
                    _ => b"WAITING",
                },
            ),
            Divider => {
                let (width, height) = w.size();
                self.rect(x, y, width.into(), height.into(), false);
            }
            Logo => self.logo(w, phase.0),
            Picture => self.picture(w, media, phase.1),
            Gauge => {
                let (width, height) = w.size();
                let mut rect = self.scaled(w.x, w.y, width, height, 33, 12);
                rect(0, 0, 31, 12, false);
                rect(1, 1, 29, 10, true);
                rect(31, 3, 2, 6, false);
                if let Some(n) = level {
                    rect(2, 2, (usize::from(n.min(100)) * 27).div_ceil(100), 8, false);
                }
            }
            Percentage => self.percentage(w, level),
            Voltage => self.voltage(w, mv),
            Source => self.label(w, if usb { b"USB" } else { b"BAT" }),
            Signal if status.is_none() => self.percentage(w, signal),
            _ => {
                let Some(st) = status else { return };
                match w.kind {
                    LayerLabel => self.label(w, b"LAYER"),
                    LayerNumber => {
                        let layer = st.layer.min(98) + 1;
                        let digits = [b'0' + layer / 10, b'0' + layer % 10];
                        self.label(w, &digits[usize::from(layer < 10)..]);
                    }
                    LayerName => self.layer_name(w, &st.layer_name),
                    Locks => self.label(
                        w,
                        &[
                            if st.locks & 1 != 0 { b'N' } else { b'-' },
                            if st.locks & 2 != 0 { b'C' } else { b'-' },
                            if st.locks & 4 != 0 { b'S' } else { b'-' },
                        ],
                    ),
                    OtherBattery => self.percentage(w, st.halves.right.level),
                    OtherVoltage => self.voltage(w, st.halves.right.millivolts),
                    SplitLink => self.label(
                        w,
                        if st.halves.right.connected {
                            b"LINKED"
                        } else {
                            b"NO LINK"
                        },
                    ),
                    Signal => match st.host {
                        Host::Bluetooth {
                            rssi_dbm: Some(dbm),
                            ..
                        } if st.online => {
                            let n = dbm.unsigned_abs();
                            let digits = [b'-', b'0' + n / 100, b'0' + n / 10 % 10, b'0' + n % 10];
                            if n < 100 {
                                self.label(w, &[b'-', digits[2], digits[3]])
                            } else {
                                self.label(w, &digits)
                            }
                        }
                        _ => self.label(w, b"--"),
                    },
                    _ => return,
                }
            }
        }
        if w.inverted {
            let (width, height) = w.size();
            for col in x..x + usize::from(width) {
                for row in y..y + usize::from(height) {
                    self.0.pixel(159 - row, col, !self.0.white(159 - row, col));
                }
            }
        }
    }

    fn picture(&mut self, w: Widget, media: &super::Media, frame: u8) {
        let (sw, sh) = (usize::from(media.width()), usize::from(media.height()));
        if sw == 0 || sh == 0 {
            return;
        }
        let (width, height) = w.size();
        let (width, height) = (usize::from(width), usize::from(height));
        let (dw, dh) = if sw * height > sh * width {
            (width, (sh * width / sw).max(1))
        } else {
            ((sw * height / sh).max(1), height)
        };
        let x = usize::from(w.x) + (width - dw) / 2;
        let y = usize::from(w.y) + (height - dh) / 2;
        for row in 0..dh {
            let start = (usize::from(frame) * sh + row * sh / dh) * sw;
            for col in 0..dw {
                self.0
                    .pixel(159 - y - row, x + col, !media.pixel(start + col * sw / dw));
            }
        }
    }

    fn logo(&mut self, w: Widget, phase: u8) {
        let (width, height) = w.size();
        let mut rect = self.scaled(w.x, w.y, width, height, 58, 54);
        let mid = 29;
        let start = 0;
        // Project the rounded keycap and sliders from apps/configurator/assets/icon.svg.
        const COS: [usize; 13] = [256, 254, 247, 237, 222, 203, 181, 156, 128, 98, 66, 33, 0];
        let angle = 12 - usize::from(phase.abs_diff(12));
        let project = |x: usize| (x * COS[angle] + 128) / 256;
        let depth = (4 * COS[12 - angle] + 128) / 256;
        let centre = if phase < 12 { mid + depth } else { mid - depth };
        for row in 0..54 {
            let y = start + row;
            let body = project(radius(row, 54, 14, 28));
            let left = mid - body - depth;
            rect(left, y, 2 * (body + depth), 1, false);
            if depth >= 2 && (2..52).contains(&row) {
                let edge = if phase < 12 { left } else { centre + body };
                rect(edge + 1, y, 2 * depth - 2, 1, true);
            }
            if (34..50).contains(&row) {
                let top = if row < 48 {
                    project(radius(row, 48, 14, 28))
                } else {
                    0
                };
                let bottom = project(radius(row - 2, 48, 14, 28));
                for x in [centre - bottom, centre + top] {
                    rect(x, y, bottom - top, 1, true);
                }
            }
        }
        for (y, knob) in [
            (start + 10, centre + project(6)),
            (start + 26, centre - project(6)),
        ] {
            for row in 0..12 {
                let r = project(radius(row, 12, 6, 6));
                rect(knob - r, y + row, 2 * r, 1, true);
            }
            for row in 0..4 {
                let r = project(radius(row, 4, 2, 16));
                rect(centre - r, y + 4 + row, 2 * r, 1, true);
            }
        }
    }
}

fn radius(row: usize, height: usize, corner: usize, half_width: usize) -> usize {
    let d = (2 * row + 1)
        .abs_diff(height)
        .saturating_sub(height - 2 * corner);
    half_width - corner + (4 * corner * corner - d * d).isqrt().div_ceil(2)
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
        b'!' => [0, 0, 95, 0, 0],
        b'"' => [0, 7, 0, 7, 0],
        b'#' => [20, 127, 20, 127, 20],
        b'$' => [36, 42, 127, 42, 18],
        b'\'' => [0, 5, 3, 0, 0],
        b'(' => [0, 28, 34, 65, 0],
        b')' => [0, 65, 34, 28, 0],
        b'*' => [20, 8, 62, 8, 20],
        b',' => [0, 80, 48, 0, 0],
        b':' => [0, 54, 54, 0, 0],
        b';' => [0, 86, 54, 0, 0],
        b'<' => [8, 20, 34, 65, 0],
        b'=' => [20; 5],
        b'>' => [0, 65, 34, 20, 8],
        b'@' => [62, 65, 93, 85, 30],
        b'[' => [0, 127, 65, 65, 0],
        b'\\' => [2, 4, 8, 16, 32],
        b']' => [0, 65, 65, 127, 0],
        b'^' => [4, 2, 1, 2, 4],
        96 => [0, 1, 2, 0, 0],
        b'{' => [8, 54, 65, 65, 0],
        b'|' => [0, 0, 127, 0, 0],
        b'}' => [0, 65, 65, 54, 8],
        b'~' => [8, 4, 8, 16, 8],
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
