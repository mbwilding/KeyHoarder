use crate::ui::theme::Palette;
use config_protocol::Side;
use rune::{Color, El, el, row};

pub struct Gauge {
    level: Option<u8>,
    ink: Color,
}

impl Gauge {
    pub fn new(p: &Palette, side: &Side) -> Self {
        let level = side.level.filter(|&n| side.connected && n <= 100);
        let ink = match level {
            Some(n @ 0..=50) => p.bad.mix(p.warn, f32::from(n) / 50.),
            Some(n) => p.warn.mix(p.battery_full, f32::from(n - 50) / 50.),
            None => p.muted,
        };
        Self { level, ink }
    }

    pub fn label(&self) -> String {
        self.level
            .map_or_else(|| "No battery reading".into(), |n| format!("{n}%"))
    }

    pub fn icon(&self) -> El {
        let mut body = el().size(22., 12.).radius(3.).border(1.5, self.ink);
        body = match self.level {
            None => body
                .center()
                .child(el().size(7., 2.).radius(1.).fill(self.ink)),
            Some(0) => body,
            Some(n) => body.child(
                el().pin(Some(3.), Some(3.), None, None)
                    .size((16. * f32::from(n) / 100.).max(1.), 6.)
                    .radius(1.)
                    .fill(self.ink),
            ),
        };
        row()
            .items_center()
            .gap(1.)
            .child(body)
            .child(el().size(2., 6.).radius(1.).fill(self.ink))
    }
}

#[test]
fn battery_gauge_distinguishes_unknown_empty_and_full() {
    use crate::ui::theme::Theme;
    for theme in [Theme::Light, Theme::Dark] {
        let p = theme.palette(false);
        let gauge = |connected, level| {
            Gauge::new(
                &p,
                &Side {
                    connected,
                    level,
                    ..Side::default()
                },
            )
        };
        for unknown in [
            gauge(false, Some(100)),
            gauge(true, None),
            gauge(true, Some(254)),
        ] {
            assert_eq!(unknown.label(), "No battery reading");
            assert_eq!(unknown.ink, p.muted);
        }
        for n in 0..=100 {
            let g = gauge(true, Some(n));
            assert_eq!(g.label(), format!("{n}%"));
            if n > 0 {
                assert_ne!(g.ink, gauge(true, Some(n - 1)).ink);
            }
        }
        for (n, target) in [(0, p.bad), (50, p.warn), (100, p.battery_full)] {
            let ink = gauge(true, Some(n)).ink;
            assert!((ink.r - target.r).abs() < 1e-6);
            assert!((ink.g - target.g).abs() < 1e-6);
            assert!((ink.b - target.b).abs() < 1e-6);
        }
    }
}
