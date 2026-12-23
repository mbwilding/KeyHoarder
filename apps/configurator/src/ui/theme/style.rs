use super::{Palette, STRONG, TOOL};
use crate::ui::{self, components::Icon};
use rune::{Color, El, col, el, row, text};
use std::f32::consts::FRAC_PI_2;

impl Palette {
    pub fn page_glow(&self) -> El {
        el().pin(Some(0.), Some(0.), Some(0.), None)
            .h(620.)
            .gradient(self.gradient.glow, self.page)
    }

    pub fn surface_hover(&self) -> Color {
        if self.dark { self.raised } else { self.chip }
    }

    pub fn option_hover(&self, current: bool) -> Color {
        match (self.dark, current) {
            (true, true) => self.selected.mix(Color::BLACK, 0.15),
            (true, false) => self.chip_hover,
            (false, true) => self.selected.mix(self.accent, 0.2),
            (false, false) => self.chip,
        }
    }

    pub fn frame(&self, base: El, line: Color) -> El {
        if self.dark {
            base
        } else {
            base.border(1., line)
        }
    }

    pub fn header(&self) -> El {
        if self.dark {
            row().fill(self.faint.alpha(0.15))
        } else {
            row().fill(self.card.alpha(0.85)).border(1., self.line)
        }
    }

    pub fn sidebar_card(&self, base: El) -> El {
        base.linear_gradient(200., [(0., self.gradient.glow), (0.55, self.card)])
    }

    pub fn action_card(&self, selected: bool, enabled: bool) -> El {
        let (idle, active) = if self.dark {
            (self.faint.alpha(0.12), self.faint.alpha(0.22))
        } else {
            (self.card, self.card.mix(self.accent, 0.07))
        };
        let mut card = col().fill(if selected { active } else { idle });
        if enabled {
            card = card.hover_fill(active);
        }
        if selected {
            card.border_gradient(2., self.gradient.start, self.gradient.end)
        } else {
            self.frame(card, self.line)
        }
    }

    pub fn button_height(&self) -> f32 {
        if self.dark { 42. } else { 36. }
    }

    pub fn button_label(&self, base: El, label: &str, ink: Color) -> El {
        let (padding, font) = if self.dark {
            (16., STRONG)
        } else {
            (14., TOOL)
        };
        let icon = match label {
            "Edit" => Some(Icon::Edit),
            "Run" if ui::room() >= 1000. => Some(Icon::Play),
            "Clear" if ui::room() >= 1000. => Some(Icon::Delete),
            "Remove" | "Delete" => Some(Icon::Delete),
            "Disconnect" => Some(Icon::Close),
            "Add virtual" | "New macro" | "New chord" | "Add to timeline" => Some(Icon::Add),
            "Install firmware" if ui::room() >= 340. => Some(Icon::Firmware),
            "Get latest firmware" | "Get matching firmware" => Some(Icon::Backup),
            "Choose a file" | "Choose Neuron file" | "Choose file for both halves" => {
                Some(Icon::Folder)
            }
            "Rescan" | "Read settings again" | "Retry connection" => Some(Icon::Refresh),
            "Connect USB" | "Connect Neuron" => Some(Icon::Wired),
            "Start recording" | "Stop recording" => Some(Icon::Record),
            "Save changes" if ui::room() >= ui::TOOLS_INLINE => Some(Icon::Save),
            "Discard changes" if ui::room() >= ui::TOOLS_INLINE => Some(Icon::Undo),
            "Back to keyboard" => Some(Icon::Back),
            _ => None,
        };
        let label = text(label).font(font).color(ink);
        let content = if let Some(icon) = icon {
            row()
                .items_center()
                .gap(6.)
                .child(icon.draw(ink, 17.))
                .child(label)
        } else {
            label
        };
        base.px(padding).h(self.button_height()).child(content)
    }

    pub fn button(&self, base: El, label: &str, enabled: bool, primary: bool) -> El {
        let g = self.gradient;
        let ink = match (enabled, primary) {
            (true, true) => g.ink,
            (true, false) => self.text,
            (false, true) => self.disabled_primary,
            (false, false) => self.faint,
        };
        let b = self.button_label(base, label, ink);
        match (enabled, primary) {
            (true, true) => b
                .linear_gradient(FRAC_PI_2, [(0., g.start), (1., g.end)])
                .hover_brightness(if self.dark { 1.15 } else { 0.93 }),
            (false, true) if !self.dark => b.fill(self.gray),
            (false, true) => b.linear_gradient(FRAC_PI_2, [(0., self.gray), (1., self.line)]),
            (true, false) if !self.dark => b
                .fill(self.card)
                .border(1., self.line.mix(self.muted, 0.16))
                .shadow(1., 2., self.text.alpha(0.08))
                .hover_fill(self.panel)
                .hover_border(self.accent)
                .press_fill(self.well),
            (true, false) => b.border(1., self.faint).hover_fill(self.chip),
            (false, false) => b.border(1., self.line),
        }
    }

    pub fn tab_marker(&self, active: bool) -> El {
        let mark = el().w(3.).h(20.).radius(2.);
        if active {
            mark.gradient(self.gradient.start, self.gradient.end)
        } else {
            mark
        }
    }
}
