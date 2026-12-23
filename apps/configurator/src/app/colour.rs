use super::State;
use config_protocol::Table;
use rune::{Color, TextEdit};
use rune_kit::Hsv;

pub fn preview([r, g, b, w]: [u8; 4]) -> [u8; 3] {
    [r, g, b].map(|c| c.saturating_add(w))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Channel(usize),
    Hex,
}

#[derive(Clone, Copy)]
struct Hsl {
    hue: f32,
    saturation: f32,
    lightness: f32,
}

impl Hsl {
    fn from_hsv(hsv: Hsv) -> Self {
        let lightness = hsv.v * (1. - hsv.s / 2.);
        let span = lightness.min(1. - lightness);
        let saturation = if span > 0. {
            (hsv.v - lightness) / span
        } else {
            hsv.s
        };
        Self {
            hue: hsv.h,
            saturation,
            lightness,
        }
    }

    fn hsv(self) -> Hsv {
        let l = self.lightness;
        let v = l + self.saturation * l.min(1. - l);
        let s = if v > 0. {
            2. * (1. - l / v)
        } else {
            self.saturation
        };
        Hsv {
            h: self.hue,
            s: s.clamp(0., 1.),
            v,
        }
    }
}

struct DragStart {
    rgbw: [u8; 4],
    hsv: Hsv,
    hsl: Option<Hsl>,
    dirty: bool,
}

#[derive(Default)]
pub struct Editor {
    pub hsv: Hsv,
    hsl: Option<Hsl>,
    white: Option<u8>,
    pub levels: [TextEdit; 4],
    pub hex: TextEdit,
    editing: Option<Input>,
    invalid: bool,
    drag: Option<DragStart>,
}

impl Editor {
    pub fn channels(&self) -> [u8; 4] {
        let [r, g, b] = self.hsv.to_srgb8();
        [r, g, b, self.white.unwrap_or_default()]
    }

    pub fn using_hsl(&self) -> bool {
        self.hsl.is_some()
    }

    pub fn set_hsl(&mut self, enabled: bool) {
        self.hsl = enabled.then(|| Hsl::from_hsv(self.hsv));
        self.sync();
    }

    pub fn values(&self) -> [u16; 4] {
        let Some(hsl) = self.hsl else {
            return self.channels().map(u16::from);
        };
        [
            hsl.hue.round() as u16,
            (hsl.saturation * 100.).round() as u16,
            (hsl.lightness * 100.).round() as u16,
            u16::from(self.white.unwrap_or_default()),
        ]
    }

    pub fn gradient(&self, i: usize, fraction: f32) -> Color {
        if i == 3 {
            return Hsv::new(0., 0., fraction).to_color();
        }
        let Some(mut hsl) = self.hsl else {
            let mut rgb = [0.; 3];
            rgb[i] = fraction;
            return Hsv::from_srgb(rgb).to_color();
        };
        match i {
            0 => Hsv::new(fraction * 360., 1., 1.).to_color(),
            1 => {
                hsl.lightness = 0.5;
                hsl.saturation = fraction;
                hsl.hsv().to_color()
            }
            _ => {
                hsl.lightness = fraction;
                hsl.hsv().to_color()
            }
        }
    }

    pub fn maximum(&self, i: usize) -> u16 {
        if self.using_hsl() {
            [360, 100, 100, 255][i]
        } else {
            255
        }
    }

    pub fn field(&mut self, input: Input) -> &mut TextEdit {
        match input {
            Input::Channel(i) => &mut self.levels[i],
            Input::Hex => &mut self.hex,
        }
    }

    fn sync(&mut self) {
        for (i, level) in self.values().into_iter().enumerate() {
            if self.editing != Some(Input::Channel(i)) {
                self.levels[i] = TextEdit::new(level.to_string());
            }
        }
        if self.editing != Some(Input::Hex) {
            let mut code = self.hsv.hex();
            if let Some(w) = self.white {
                code.push_str(&format!("{w:02x}"));
            }
            self.hex = TextEdit::new(code);
        }
    }

    pub fn spectrum(&mut self, hsv: Hsv) {
        self.hsv = hsv;
        if self.using_hsl() {
            self.hsl = Some(Hsl::from_hsv(hsv));
        }
        self.sync();
    }

    pub fn channel(&mut self, i: usize, level: u16) {
        let level = level.min(self.maximum(i));
        if i == 3 {
            self.white = self.white.map(|_| level as u8);
        } else if let Some(hsl) = &mut self.hsl {
            match i {
                0 => hsl.hue = f32::from(level),
                1 => hsl.saturation = f32::from(level) / 100.,
                _ => hsl.lightness = f32::from(level) / 100.,
            }
            self.hsv = hsl.hsv();
        } else {
            let mut rgb = self.hsv.to_srgb8();
            rgb[i] = level as u8;
            self.hsv = Hsv::from_srgb8(rgb).keep_hue(self.hsv);
        }
        self.sync();
    }

    pub fn invalid(&self, input: Input) -> bool {
        self.editing == Some(input) && self.invalid
    }

    pub fn type_value(&mut self, input: Input) {
        self.editing = Some(input);
        self.invalid = self.parse(input).is_none();
    }

    fn parse(&mut self, input: Input) -> Option<()> {
        match input {
            Input::Channel(i) => {
                let level = self.levels[i].text.trim().parse().ok()?;
                if level > self.maximum(i) {
                    return None;
                }
                self.channel(i, level);
            }
            Input::Hex => {
                let code = self.hex.text.trim();
                let digits = code.strip_prefix('#').unwrap_or(code);
                if !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return None;
                }
                let rgb = if self.white.is_some() && digits.len() == 8 {
                    self.white = Some(u8::from_str_radix(&digits[6..], 16).ok()?);
                    &digits[..6]
                } else {
                    digits
                };
                self.spectrum(Hsv::from_hex(rgb)?.keep_hue(self.hsv));
            }
        }
        Some(())
    }
}

impl State {
    pub fn choose_color(&mut self, entry: u8) {
        let Some(kb) = &self.kb else { return };
        let Some(rgbw) = kb.palette_entry(entry) else {
            return;
        };
        let [r, g, b, w] = rgbw;
        let rgb = if kb.white() { [r, g, b] } else { preview(rgbw) };
        let hsl = self.ui.colour_editor.using_hsl();
        self.ui.color = entry;
        self.ui.colour_editor = Editor {
            hsv: Hsv::from_srgb8(rgb),
            white: kb.white().then_some(w),
            ..Editor::default()
        };
        self.ui.colour_editor.set_hsl(hsl);
    }

    pub(crate) fn finish_colour(&mut self, input: Input) {
        if self.ui.colour_editor.editing != Some(input) {
            return;
        }
        if !self.ui.colour_editor.invalid {
            self.ui.colour_editor.editing = None;
            self.ui.colour_editor.sync();
            self.commit_color();
        } else {
            self.choose_color(self.ui.color);
        }
    }

    pub(crate) fn drag_colour(&mut self, change: impl FnOnce(&mut Editor)) {
        let Some(kb) = &mut self.kb else { return };
        let entry = self.ui.color;
        let editor = &mut self.ui.colour_editor;
        if editor.drag.is_none() {
            let Some(rgbw) = kb.palette_entry(entry) else {
                return;
            };
            editor.drag = Some(DragStart {
                rgbw,
                hsv: editor.hsv,
                hsl: editor.hsl,
                dirty: kb.dirty,
            });
        }
        change(editor);
        kb.colour_preview = Some((entry, editor.channels()));
        if self.pending == 0 {
            self.flush_colour_preview();
        }
    }

    pub(super) fn flush_colour_preview(&mut self) {
        if let Some((entry, rgbw)) = self.kb.as_mut().and_then(|kb| kb.colour_preview.take()) {
            self.write_bytes(Table::Palette, usize::from(entry) * 4, &rgbw);
        }
    }

    pub(crate) fn finish_colour_drag(&mut self, cancel: bool) {
        let editor = &mut self.ui.colour_editor;
        let Some(start) = editor.drag.take() else {
            return;
        };
        if cancel {
            editor.hsv = start.hsv;
            editor.hsl = start.hsl;
            editor.white = editor.white.map(|_| start.rgbw[3]);
            editor.sync();
            if let Some(kb) = &mut self.kb {
                kb.colour_preview = Some((self.ui.color, start.rgbw));
            }
        }
        self.flush_colour_preview();
        if let Some(kb) = &mut self.kb
            && kb.palette_entry(self.ui.color) == Some(start.rgbw)
        {
            kb.dirty = start.dirty;
        }
    }

    pub fn commit_color(&mut self) {
        self.write_bytes(
            Table::Palette,
            usize::from(self.ui.color) * 4,
            &self.ui.colour_editor.channels(),
        );
    }
}
