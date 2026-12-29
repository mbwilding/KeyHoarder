use super::{DisplayMode, MEDIA_BYTES, Media};

pub const WIDTH: u8 = 68;
pub const HEIGHT: u8 = 160;
pub const CAPACITY: usize = 20;
pub const TEXT_LEN: usize = 11;
pub const LAYOUT_BYTES: usize = 505;
pub const SCREENS_BYTES: usize = 1 + 2 * LAYOUT_BYTES;
const OLD_SLOTS: usize = 12;
const OLD_WIDGETS: usize = 1 + 4 * OLD_SLOTS;
const OLD_BYTES: usize = OLD_WIDGETS + MEDIA_BYTES;
const VERSION: u8 = 0x80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Header,
    Status,
    Divider,
    LayerLabel,
    LayerNumber,
    LayerName,
    Logo,
    Gauge,
    Percentage,
    Voltage,
    Source,
    Signal,
    Locks,
    OtherBattery,
    OtherVoltage,
    SplitLink,
    Picture,
    Connection,
    Bars,
    Text,
    Rectangle,
    Outline,
    Radio,
    SlotState,
    SlotMark,
}

impl Kind {
    pub const ALL: [Self; 25] = [
        Self::Header,
        Self::Status,
        Self::Divider,
        Self::LayerLabel,
        Self::LayerNumber,
        Self::LayerName,
        Self::Logo,
        Self::Gauge,
        Self::Percentage,
        Self::Voltage,
        Self::Source,
        Self::Signal,
        Self::Locks,
        Self::OtherBattery,
        Self::OtherVoltage,
        Self::SplitLink,
        Self::Picture,
        Self::Connection,
        Self::Bars,
        Self::Text,
        Self::Rectangle,
        Self::Outline,
        Self::Radio,
        Self::SlotState,
        Self::SlotMark,
    ];

    pub fn resizable(self) -> bool {
        self.shape()
            || matches!(
                self,
                Self::Divider
                    | Self::Gauge
                    | Self::Picture
                    | Self::Logo
                    | Self::Bars
                    | Self::Radio
                    | Self::SlotMark
            )
    }

    pub fn shape(self) -> bool {
        matches!(self, Self::Rectangle | Self::Outline)
    }

    pub fn supported(self, right: bool) -> bool {
        !right
            || matches!(
                self,
                Self::Header
                    | Self::Status
                    | Self::Divider
                    | Self::Logo
                    | Self::Picture
                    | Self::Connection
                    | Self::Bars
                    | Self::Text
                    | Self::Rectangle
                    | Self::Outline
                    | Self::Radio
                    | Self::Gauge
                    | Self::Percentage
                    | Self::Voltage
                    | Self::Source
                    | Self::Signal
            )
    }

    pub const fn max_scale(self) -> u8 {
        match self {
            Self::Header
            | Self::Divider
            | Self::Logo
            | Self::Rectangle
            | Self::Outline
            | Self::Radio
            | Self::SlotMark => 1,
            Self::LayerNumber | Self::Picture | Self::Text => 5,
            Self::Source | Self::Locks => 3,
            _ => 2,
        }
    }

    pub const fn widget(self, x: u8, y: u8, scale: u8) -> Widget {
        Widget {
            kind: self,
            slot: 1,
            centre_idle: false,
            x,
            y,
            scale,
            inverted: false,
            bounds: if matches!(self, Self::Rectangle | Self::Outline) {
                (WIDTH, 16)
            } else {
                (0, 0)
            },
            text: if matches!(self, Self::Text) {
                *b"Text\0\0\0\0\0\0\0"
            } else {
                [0; TEXT_LEN]
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Widget {
    pub kind: Kind,
    pub slot: u8,
    pub centre_idle: bool,
    pub x: u8,
    pub y: u8,
    pub scale: u8,
    pub inverted: bool,
    pub bounds: (u8, u8),
    pub text: [u8; TEXT_LEN],
}

impl Widget {
    pub fn caption(&self) -> &[u8] {
        let n = self.text.iter().position(|&ch| ch == 0).unwrap_or(TEXT_LEN);
        &self.text[..n]
    }

    pub fn max_scale(&self) -> u8 {
        if self.kind == Kind::Text {
            let width = self.caption().len().max(1) as u8 * 6 - 1;
            self.kind.max_scale().min(WIDTH / width)
        } else {
            self.kind.max_scale()
        }
    }

    pub fn set_text(&mut self, text: &str) {
        if self.kind != Kind::Text {
            return;
        }
        self.text = [0; TEXT_LEN];
        for (out, ch) in self.text.iter_mut().zip(text.chars()) {
            *out = if (' '..='~').contains(&ch) {
                ch as u8
            } else {
                b'?'
            };
        }
        self.scale = self.scale.min(self.max_scale());
        self.place(self.x.into(), self.y.into());
    }

    pub fn set_bounds(&mut self, width: u8, height: u8) {
        if self.kind.resizable() {
            let width = width.clamp(1, WIDTH);
            let height = if self.kind == Kind::Logo {
                ((u16::from(width) * 54 + 29) / 58).max(1) as u8
            } else {
                height.clamp(1, HEIGHT)
            };
            self.bounds = (width, height);
            self.place(self.x.into(), self.y.into());
        }
    }

    fn custom_size(self) -> bool {
        self.bounds != (0, 0) && !self.kind.shape()
    }

    pub fn size(self) -> (u8, u8) {
        if self.custom_size() {
            return self.bounds;
        }
        let s = self.scale;
        match self.kind {
            Kind::Header => (WIDTH, 16),
            Kind::Connection => (23 * s, 7 * s),
            Kind::Bars => (23 * s, 10 * s),
            Kind::SlotState => (29 * s, 7 * s),
            Kind::SlotMark => (22, 13),
            Kind::Radio => (47, 25),
            Kind::Rectangle | Kind::Outline => self.bounds,
            Kind::Text => ((self.caption().len().max(1) as u8 * 6 - 1) * s, 7 * s),
            Kind::Divider => (64, 1),
            Kind::Picture => match s {
                1 => (22, 22),
                2 => (36, 36),
                3 => (58, 58),
                4 => (68, 68),
                _ => (WIDTH, HEIGHT),
            },
            Kind::Logo => (58, 54),
            Kind::Gauge => (33 * s, 12 * s),
            Kind::LayerName if s == 0 => (WIDTH, 18),
            Kind::LayerName => (WIDTH, if s == 1 { 18 } else { 46 }),
            Kind::Status | Kind::SplitLink => (WIDTH, if s == 1 { 7 } else { 30 }),
            Kind::LayerNumber => (11 * s, 7 * s),
            Kind::Source | Kind::Locks => (17 * s, 7 * s),
            Kind::Percentage | Kind::OtherBattery | Kind::Signal => (23 * s, 7 * s),
            Kind::Voltage | Kind::OtherVoltage | Kind::LayerLabel => (29 * s, 7 * s),
        }
    }

    pub fn place(&mut self, x: i32, y: i32) {
        let (w, h) = self.size();
        self.centre_idle = false;
        self.x = x.clamp(0, i32::from(WIDTH - w)) as u8;
        self.y = y.clamp(0, i32::from(HEIGHT - h)) as u8;
    }

    pub fn resize(&mut self, scale: u8) {
        let (w, h) = self.size();
        if !self.kind.shape() {
            self.bounds = (0, 0);
        }
        self.scale = scale.clamp(u8::from(self.kind != Kind::LayerName), self.max_scale());
        let (nw, nh) = self.size();
        self.place(
            i32::from(self.x) + (i32::from(w) - i32::from(nw)) / 2,
            i32::from(self.y) + (i32::from(h) - i32::from(nh)) / 2,
        );
    }

    pub(crate) fn valid(self, right: bool) -> bool {
        if !(1..=5).contains(&self.slot)
            || !self.kind.supported(right)
            || self.scale > self.max_scale()
            || (self.scale == 0 && self.kind != Kind::LayerName)
        {
            return false;
        }
        let (w, h) = self.size();
        (1..=WIDTH).contains(&w)
            && (1..=HEIGHT).contains(&h)
            && self.x <= WIDTH - w
            && self.y <= HEIGHT - h
    }
}

pub type Widgets = [Option<Widget>; CAPACITY];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Main,
    Bluetooth,
    Startup,
    Setup,
}

impl Page {
    pub const EXTRA: [Self; 3] = [Self::Bluetooth, Self::Startup, Self::Setup];

    pub fn accepts(self, kind: Kind, right: bool) -> bool {
        if self == Self::Main {
            return kind.supported(right)
                && !matches!(kind, Kind::Radio | Kind::SlotState | Kind::SlotMark);
        }
        if self == Self::Bluetooth && right {
            return false;
        }
        matches!(
            kind,
            Kind::Text
                | Kind::Divider
                | Kind::Rectangle
                | Kind::Outline
                | Kind::Radio
                | Kind::Picture
                | Kind::Logo
        ) || (self == Self::Bluetooth && matches!(kind, Kind::SlotState | Kind::SlotMark))
    }

    pub fn defaults(self) -> Widgets {
        use Kind::*;
        let mut widgets = [None; CAPACITY];
        let label = |text: &str, y| {
            let mut w = Text.widget(0, y, 1);
            w.set_text(text);
            w.x = (WIDTH - w.size().0) / 2;
            Some(w)
        };
        match self {
            Self::Main => (),
            Self::Startup => {
                widgets[0] = Some(Radio.widget(10, 55, 1));
                widgets[1] = label("STARTING", 90);
            }
            Self::Setup => {
                widgets[0] = Some(Rectangle.widget(0, 0, 1));
                widgets[1] = label("SETUP", 4);
                widgets[2] = Some(Radio.widget(10, 36, 1));
                widgets[3] = label("PAIR BOTH", 78);
                widgets[4] = label("HALVES IN", 92);
                widgets[5] = label("INSTALLER", 106);
            }
            Self::Bluetooth => {
                widgets[0] = Some(Rectangle.widget(0, 0, 1));
                widgets[1] = label("BLUETOOTH", 4);
                for i in 0..5 {
                    let y = 26 + 22 * i as u8;
                    let slot = i as u8 + 1;
                    let mut digit = Text.widget(8, y + 3, 1);
                    digit.text = [0; TEXT_LEN];
                    digit.text[0] = b'0' + slot;
                    widgets[2 + i * 3] = Some(Widget {
                        slot,
                        ..SlotMark.widget(0, y, 1)
                    });
                    widgets[3 + i * 3] = Some(digit);
                    widgets[4 + i * 3] = Some(Widget {
                        slot,
                        ..SlotState.widget(24, y + 3, 1)
                    });
                }
                widgets[17] = Some(Divider.widget(2, 139, 1));
                widgets[18] = label("SELECT SLOT", 147);
            }
        }
        widgets
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub legacy: bool,
    pub enabled: bool,
    pub mode: DisplayMode,
    pub media: Media,
    pub widgets: Widgets,
    pages: [Option<Widgets>; 3],
}

impl Layout {
    pub const fn factory(right: bool, mode: DisplayMode) -> Self {
        Self::defaults(right, mode, false)
    }

    pub const fn defaults(right: bool, mode: DisplayMode, legacy: bool) -> Self {
        use Kind::*;
        let mut widgets = [None; CAPACITY];
        widgets[0] = Some(if legacy {
            Header.widget(0, 0, 1)
        } else {
            Widget {
                centre_idle: true,
                ..Connection.widget(6, 4, 1)
            }
        });
        widgets[1] = Some(Status.widget(0, 23, 1));
        widgets[2] = Some(Divider.widget(2, 36, 1));
        if right {
            widgets[3] = Some(Logo.widget(5, 47, 1));
        } else {
            widgets[3] = Some(LayerLabel.widget(19, 44, 1));
            widgets[4] = Some(LayerNumber.widget(12, 56, 4));
            widgets[5] = Some(LayerName.widget(0, 89, 0));
        }
        widgets[6] = Some(Divider.widget(2, 112, 1));
        widgets[7] = Some(Gauge.widget(3, 122, 1));
        widgets[8] = Some(Percentage.widget(42, 125, 1));
        widgets[9] = Some(Voltage.widget(3, 143, 1));
        widgets[10] = Some(Source.widget(48, 143, 1));
        if !legacy {
            widgets[12] = Some(Bars.widget(38, 3, 1));
            widgets[13] = Some(Rectangle.widget(0, 0, 1));
        }
        Self {
            legacy,
            enabled: true,
            mode,
            media: Media::EMPTY,
            pages: [None; 3],
            widgets,
        }
    }

    pub fn upgrade(&mut self) {
        if !self.legacy {
            return;
        }
        self.legacy = false;
        for i in 0..OLD_SLOTS {
            let Some(w) = self.widgets[i] else { continue };
            if w.kind != Kind::Header {
                continue;
            }
            let mut free = (OLD_SLOTS..CAPACITY)
                .chain(0..OLD_SLOTS)
                .filter(|&i| self.widgets[i].is_none());
            let Some(bars) = free.next() else { break };
            let rect = free.next();
            if !w.inverted && rect.is_none() {
                break;
            }
            let old = self.widgets;
            self.widgets[i] = Some(Widget {
                centre_idle: true,
                ..Kind::Connection.widget(6, w.y + 4, 1)
            });
            self.widgets[bars] = Some(Kind::Bars.widget(38, w.y + 3, 1));
            if let Some(index) = rect
                && !w.inverted
            {
                self.widgets[index] = Some(Kind::Rectangle.widget(0, w.y, 1));
            }
            if !self.fits() {
                self.widgets = old;
                break;
            }
        }
    }

    pub fn capacity(&self) -> usize {
        if self.legacy { OLD_SLOTS } else { CAPACITY }
    }

    pub fn available(&self, kind: Kind) -> bool {
        if self.legacy {
            kind as u8 <= Kind::Picture as u8
        } else {
            kind != Kind::Header
        }
    }

    pub fn page(&self, page: Page) -> Widgets {
        if page == Page::Main {
            self.widgets
        } else {
            self.pages[page as usize - 1].unwrap_or_else(|| page.defaults())
        }
    }

    pub fn set_page(&mut self, page: Page, widgets: Widgets) {
        if page == Page::Main {
            self.widgets = widgets;
        } else {
            self.pages[page as usize - 1] = (widgets != page.defaults()).then_some(widgets);
        }
    }

    pub fn has_picture(&self) -> bool {
        core::iter::once(&self.widgets)
            .chain(self.pages.iter().flatten())
            .any(|widgets| widgets.iter().flatten().any(|w| w.kind == Kind::Picture))
    }

    pub fn animated(&self) -> bool {
        self.animated_on(Page::Main)
    }

    pub fn animated_on(&self, page: Page) -> bool {
        self.enabled
            && self.page(page).iter().flatten().any(|w| {
                w.kind == Kind::Logo || (w.kind == Kind::Picture && self.media.frames() > 1)
            })
    }

    pub fn wire_len(&self) -> usize {
        if self.legacy {
            return if self.media.frames() == 0 {
                OLD_WIDGETS
            } else {
                OLD_BYTES
            };
        }
        self.widget_bytes() + self.media.used()
    }

    fn widget_bytes(&self) -> usize {
        core::iter::once(&self.widgets)
            .chain(self.pages.iter().flatten())
            .map(|widgets| {
                4 + widgets
                    .iter()
                    .flatten()
                    .map(|w| {
                        4 + if w.kind == Kind::Text {
                            w.caption().len()
                        } else if w.custom_size() {
                            2
                        } else {
                            0
                        }
                    })
                    .sum::<usize>()
            })
            .sum()
    }

    pub fn media_pixels(&self) -> usize {
        if self.legacy {
            return super::MAX_PIXELS;
        }
        super::Media::budget(LAYOUT_BYTES.saturating_sub(self.widget_bytes()))
    }

    pub fn fits(&self) -> bool {
        self.wire_len() <= LAYOUT_BYTES
    }

    pub fn encode(&self) -> [u8; LAYOUT_BYTES] {
        let mut out = [0; LAYOUT_BYTES];
        if !self.fits() {
            return out;
        }
        out[0] = u8::from(self.enabled) | (u8::from(self.mode == DisplayMode::Light) << 1);
        if self.legacy {
            for (slot, item) in out[1..OLD_WIDGETS]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(self.widgets)
            {
                if let Some(w) = item {
                    *slot = [
                        w.kind as u8 + 1,
                        w.x,
                        w.y,
                        w.scale | (u8::from(w.inverted) << 7),
                    ];
                }
            }
            out[OLD_WIDGETS..OLD_BYTES].copy_from_slice(&self.media.0);
            return out;
        }
        out[0] |= VERSION | (u8::from(self.media.frames() > 0) << 2);
        let mut at = Self::pack(&self.widgets, &mut out);
        for (index, page) in self.pages.iter().enumerate() {
            if let Some(widgets) = page {
                out[0] |= 8 << index;
                at += Self::pack(widgets, &mut out[at..]);
            }
        }
        let len = self.media.used();
        out[at..at + len].copy_from_slice(&self.media.0[..len]);
        out
    }

    fn pack(widgets: &Widgets, out: &mut [u8]) -> usize {
        let mut at = 4;
        for (i, item) in widgets.iter().enumerate() {
            let Some(w) = item else { continue };
            out[1 + i / 8] |= 1 << (i % 8);
            let mut style = w.scale | (u8::from(w.inverted) << 7);
            let value = if w.kind.shape() {
                [
                    0x80 | w.bounds.0,
                    w.x | (u8::from(w.kind == Kind::Outline) << 7),
                    w.y,
                    w.bounds.1,
                ]
            } else {
                if w.kind == Kind::Text {
                    style |= (w.caption().len() as u8) << 3;
                } else if w.custom_size() {
                    style |= 64;
                }
                if w.kind == Kind::Connection && w.centre_idle {
                    style |= 8;
                }
                if matches!(w.kind, Kind::SlotMark | Kind::SlotState) {
                    style |= (w.slot - 1) << 3;
                }
                [w.kind as u8 + 1, w.x, w.y, style]
            };
            out[at..at + 4].copy_from_slice(&value);
            at += 4;
            if w.kind == Kind::Text {
                let len = w.caption().len();
                out[at..at + len].copy_from_slice(w.caption());
                at += len;
            } else if w.custom_size() {
                out[at..at + 2].copy_from_slice(&[w.bounds.0, w.bounds.1]);
                at += 2;
            }
        }
        at
    }

    pub fn decode(bytes: &[u8], right: bool) -> Option<Self> {
        let flags = *bytes.first()?;
        let legacy = flags & VERSION == 0;
        if legacy {
            if !matches!(bytes.len(), OLD_WIDGETS | OLD_BYTES) || flags > 3 {
                return None;
            }
        } else if bytes.len() < 4
            || bytes.len() > LAYOUT_BYTES
            || flags & 0x40 != 0
            || bytes[3] > 15
        {
            return None;
        }
        let mut layout = Self {
            legacy,
            enabled: flags & 1 != 0,
            mode: if flags & 2 != 0 {
                DisplayMode::Light
            } else {
                DisplayMode::Dark
            },
            media: Media::EMPTY,
            pages: [None; 3],
            widgets: [None; CAPACITY],
        };
        let (widgets, mut at) = Self::unpack(bytes, right, legacy)?;
        layout.widgets = widgets;
        for (i, page) in Page::EXTRA.into_iter().enumerate() {
            if flags & (8 << i) != 0 {
                if right && page == Page::Bluetooth {
                    return None;
                }
                let (widgets, n) = Self::unpack(&bytes[at..], right, false)?;
                if widgets
                    .iter()
                    .flatten()
                    .any(|w| !page.accepts(w.kind, right))
                {
                    return None;
                }
                layout.pages[i] = Some(widgets);
                at += n;
            }
        }
        if legacy && bytes.len() == OLD_BYTES {
            layout.media = Media::decode(&bytes[at..])?;
        } else if !legacy {
            if flags & 4 != 0 {
                let rest = &bytes[at..];
                let mut media = [0; MEDIA_BYTES];
                let n = rest.len().min(MEDIA_BYTES);
                media[..n].copy_from_slice(&rest[..n]);
                layout.media = Media::decode(&media)?;
                if layout.media.frames() == 0 || layout.media.used() > n {
                    return None;
                }
                at += layout.media.used();
            }
            if at != bytes.len()
                && (bytes.len() != LAYOUT_BYTES || bytes[at..].iter().any(|&v| v != 0))
            {
                return None;
            }
        }
        if core::iter::once(&layout.widgets)
            .chain(layout.pages.iter().flatten())
            .any(|widgets| {
                widgets
                    .iter()
                    .flatten()
                    .filter(|w| w.kind == Kind::Picture)
                    .count()
                    > 1
            })
        {
            return None;
        }
        (layout.has_picture() == (layout.media.frames() != 0)).then_some(layout)
    }

    fn unpack(bytes: &[u8], right: bool, legacy: bool) -> Option<(Widgets, usize)> {
        let mut at = if legacy { 1 } else { 4 };
        let mut widgets = [None; CAPACITY];
        if !legacy && (bytes.len() < 4 || bytes[3] > 15) {
            return None;
        }
        for (i, item) in
            widgets
                .iter_mut()
                .enumerate()
                .take(if legacy { OLD_SLOTS } else { CAPACITY })
        {
            if !legacy && bytes[1 + i / 8] & (1 << (i % 8)) == 0 {
                continue;
            }
            let [id, x, y, style]: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
            at += 4;
            if legacy && [id, x, y, style] == [0; 4] {
                continue;
            }
            let w = if !legacy && id & 128 != 0 {
                let kind = if x & 128 != 0 {
                    Kind::Outline
                } else {
                    Kind::Rectangle
                };
                let mut w = kind.widget(x & 127, y, 1);
                w.bounds = (id & 127, style);
                w
            } else {
                let kind = *Kind::ALL.get(usize::from(id.checked_sub(1)?))?;
                if kind.shape() || (legacy && kind as u8 > Kind::Picture as u8) {
                    return None;
                }
                let mut w = kind.widget(x, y, style & 7);
                w.inverted = style & 128 != 0;
                let mut style = style;
                if kind == Kind::Connection && style & 8 != 0 {
                    w.centre_idle = true;
                    style &= !8;
                }
                if matches!(kind, Kind::SlotMark | Kind::SlotState) {
                    w.slot = 1 + ((style >> 3) & 7);
                    style &= !0x38;
                }
                if kind == Kind::Text {
                    let n = usize::from((style >> 3) & 15);
                    let text = bytes.get(at..at + n)?;
                    if !text.iter().all(|&b| (32..=126).contains(&b)) {
                        return None;
                    }
                    w.text = [0; TEXT_LEN];
                    w.text.get_mut(..n)?.copy_from_slice(text);
                    at += n;
                } else if !legacy && style & 0x78 == 64 && kind.resizable() {
                    w.bounds = (*bytes.get(at)?, *bytes.get(at + 1)?);
                    if w.bounds == (0, 0) {
                        return None;
                    }
                    at += 2;
                } else if style & 0x78 != 0 {
                    return None;
                }
                w
            };
            if !w.valid(right) {
                return None;
            }
            *item = Some(w);
        }
        Some((widgets, at))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screens {
    pub factory_mode: DisplayMode,
    pub layouts: [Layout; 2],
}

impl Screens {
    pub const fn factory(mode: DisplayMode) -> Self {
        Self {
            factory_mode: mode,
            layouts: [Layout::factory(false, mode), Layout::factory(true, mode)],
        }
    }

    pub fn wire_len(&self) -> usize {
        if self.layouts[0].legacy {
            1 + 2 * OLD_BYTES
        } else {
            SCREENS_BYTES
        }
    }

    pub fn encode(&self) -> [u8; SCREENS_BYTES] {
        let mut data = [0; SCREENS_BYTES];
        let size = self.wire_len() / 2;
        data[0] = if self.layouts[0].legacy { 2 } else { 4 }
            | u8::from(self.factory_mode == DisplayMode::Light);
        for (slot, layout) in data[1..self.wire_len()].chunks_mut(size).zip(&self.layouts) {
            slot.copy_from_slice(&layout.encode()[..size]);
        }
        data
    }

    pub fn decode(data: &[u8]) -> Option<Self> {
        let size = match *data.first()? >> 1 {
            1 => OLD_BYTES,
            2 => LAYOUT_BYTES,
            _ => return None,
        };
        if data.len() != 1 + 2 * size {
            return None;
        }
        let layouts = [
            Layout::decode(&data[1..1 + size], false)?,
            Layout::decode(&data[1 + size..], true)?,
        ];
        Some(Self {
            factory_mode: if data[0] & 1 != 0 {
                DisplayMode::Light
            } else {
                DisplayMode::Dark
            },
            layouts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Frame, View};

    #[test]
    fn current_firmware_and_legacy_backups_have_matching_defaults() {
        let mut old = Screens::factory(DisplayMode::Light);
        for (i, layout) in old.layouts.iter_mut().enumerate() {
            *layout = Layout::defaults(i == 1, DisplayMode::Light, true);
            let bytes = layout.encode();
            assert_eq!(Layout::decode(&bytes[..OLD_WIDGETS], i == 1), Some(*layout));
        }
        assert_eq!(old.wire_len(), 987);
        let mut new = Screens::decode(&old.encode()[..old.wire_len()]).unwrap();
        assert_eq!(old, new);
        for l in &mut new.layouts {
            l.upgrade();
        }
        assert_eq!(new, Screens::factory(DisplayMode::Light));
        for online in [false, true] {
            for host in [
                keyboard_links::Host::Usb,
                keyboard_links::Host::Bluetooth {
                    slot: 1,
                    rssi_dbm: Some(-70),
                },
            ] {
                let view = View::Host(keyboard_links::Status {
                    host,
                    online,
                    layer: 1,
                    layer_name: [0; 12],
                    locks: 0,
                    halves: Default::default(),
                });
                let mut a = Frame::WHITE;
                let mut b = Frame::WHITE;
                view.render_layout(&mut a, &old.layouts[0], 0);
                view.render_layout(&mut b, &new.layouts[0], 0);
                assert!(a == b);
            }
            let view = View::Right {
                signal_percent: online.then_some(62),
                level: Some(75),
                millivolts: 4000,
                usb: false,
            };
            let mut a = Frame::WHITE;
            let mut b = Frame::WHITE;
            view.render_layout(&mut a, &old.layouts[1], 0);
            view.render_layout(&mut b, &new.layouts[1], 0);
            assert!(a == b);
        }
    }

    #[test]
    fn pages_round_trip_with_artwork_and_reject_truncated_data() {
        let mut l = Layout::factory(false, DisplayMode::Dark);
        for page in Page::EXTRA {
            let mut widgets = l.page(page);
            let mut t = Kind::Text.widget(2, 120, 1);
            t.set_text("Hello!");
            widgets[1] = Some(t);
            l.set_page(page, widgets);
        }
        l.widgets[11] = Some(Kind::Picture.widget(0, 0, 1));
        l.media = Media::new(12, 12, &[12, 12]).unwrap();
        l.media.set(281);
        let n = l.wire_len();
        assert!(l.fits());
        let bytes = l.encode();
        assert_eq!(Layout::decode(&bytes, false), Some(l));
        assert_eq!(Layout::decode(&bytes[..n], false), Some(l));
        for end in 0..n {
            assert!(Layout::decode(&bytes[..end], false).is_none());
        }
        assert!(Layout::decode(&bytes, true).is_none());
        let mut image = Frame::WHITE;
        View::Starting.render_layout(&mut image, &l, 0);
        let mut default = Frame::WHITE;
        View::Starting.render(&mut default);
        assert!(image != default);
        l.media = Media::new(58, 58, &[10]).unwrap();
        assert!(!l.fits());
    }

    #[test]
    fn graphics_reach_both_corners_without_clipping_and_captions_fit() {
        let mut w = Kind::Text.widget(60, 140, 5);
        w.set_text("123456789012");
        assert_eq!(w.caption(), b"12345678901");
        assert!(w.valid(false));
        let view = View::Right {
            signal_percent: Some(90),
            level: Some(80),
            millivolts: 4000,
            usb: true,
        };
        let mut layout = Layout::factory(true, DisplayMode::Light);
        layout.widgets.fill(None);
        for kind in [
            Kind::Logo,
            Kind::Gauge,
            Kind::Bars,
            Kind::Outline,
            Kind::Rectangle,
            Kind::Divider,
        ] {
            for width in [1, 15, 36, 58, 68] {
                let mut w = kind.widget(0, 0, 1);
                w.set_bounds(width, HEIGHT);
                w.place(100, 200);
                layout.widgets[0] = Some(w);
                assert_eq!(Layout::decode(&layout.encode(), true), Some(layout));
                for phase in 0..24 {
                    view.render_layout(&mut Frame::WHITE.clone(), &layout, phase * crate::FRAME_MS);
                }
            }
        }
    }
}
