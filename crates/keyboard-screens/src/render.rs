use super::*;
use keyboard_links::Status;

pub const FRAME_MS: u64 = 66;

pub trait Surface {
    fn clear(&mut self);
    fn invert(&mut self);
    fn pixel(&mut self, x: usize, y: usize, white: bool);
    fn white(&self, x: usize, y: usize) -> bool;
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Starting,
    Unpaired,
    Slots([bool; 5]),
    Host(Status),
    Wireless {
        status: Status,
        active: bool,
        saved: bool,
        usb: bool,
    },
    Right {
        signal_percent: Option<u8>,
        level: Option<u8>,
        millivolts: u16,
        usb: bool,
    },
}

impl View {
    pub fn render(self, frame: &mut impl Surface) {
        self.render_mode(frame, DisplayMode::default());
    }

    pub fn render_mode(self, frame: &mut impl Surface, mode: DisplayMode) {
        self.render_at(frame, mode, 0);
    }

    pub fn render_at(self, frame: &mut impl Surface, mode: DisplayMode, now_ms: u64) {
        self.render_layout(frame, &self.factory(mode), now_ms);
    }

    pub fn factory(self, mode: DisplayMode) -> Layout {
        Layout::factory(matches!(self, Self::Right { .. }), mode)
    }

    pub fn render_layout(self, frame: &mut impl Surface, layout: &Layout, now_ms: u64) {
        self.draw(frame, layout, self.phase(layout, now_ms));
    }

    pub fn page(self) -> Page {
        match self {
            Self::Starting => Page::Startup,
            Self::Unpaired => Page::Setup,
            Self::Slots(_) => Page::Bluetooth,
            _ => Page::Main,
        }
    }

    pub fn positioned(self, mut w: Widget) -> Widget {
        if w.centre_idle && w.kind == Kind::Connection {
            let has_signal = match self {
                Self::Right { signal_percent, .. } => signal_percent.is_some(),
                Self::Host(st) | Self::Wireless { status: st, .. } => {
                    st.online
                        && matches!(
                            st.host,
                            keyboard_links::Host::Bluetooth {
                                rssi_dbm: Some(_),
                                ..
                            }
                        )
                }
                _ => false,
            };
            if !has_signal {
                w.x = (WIDTH - w.size().0) / 2;
            }
        }
        w
    }

    pub fn phase(self, layout: &Layout, now_ms: u64) -> (u8, u8) {
        if !layout.enabled {
            return (0, 0);
        }
        let widgets = layout.page(self.page());
        let contains = |kind| widgets.iter().flatten().any(|w| w.kind == kind);
        let logo = if contains(Kind::Logo) {
            ((now_ms / FRAME_MS) % 24) as u8
        } else {
            0
        };
        (
            logo,
            if contains(Kind::Picture) {
                layout.media.frame(now_ms)
            } else {
                0
            },
        )
    }

    pub fn draw(self, frame: &mut impl Surface, layout: &Layout, phase: (u8, u8)) {
        frame.clear();
        if !layout.enabled {
            return;
        }
        let mut c = Canvas(frame);
        let widgets = layout.page(self.page());
        for &widget in widgets.iter().flatten() {
            if !widget.kind.shape()
                && widget.kind != Kind::SlotMark
                && widget.valid(matches!(self, Self::Right { .. }))
            {
                c.widget(self.positioned(widget), self, phase, &layout.media);
            }
        }
        for &widget in widgets.iter().flatten() {
            let marked = widget.kind == Kind::SlotMark
                && matches!(self, Self::Slots(values) if values[usize::from(widget.slot-1)]);
            if (widget.kind.shape() || marked) && widget.valid(false) {
                c.shape(widget);
            }
        }
        if layout.mode == DisplayMode::Dark {
            frame.invert();
        }
    }
}
