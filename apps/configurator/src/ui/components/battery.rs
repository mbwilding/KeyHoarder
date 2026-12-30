use crate::ui::{
    components::controls,
    theme::{self, Palette},
};
use config_protocol::{Link, Side};
use rune::{Color, El, col, el, row, text};

pub fn status(side: &Side, simulated: bool) -> &'static str {
    if !side.connected {
        return tr!("battery.disconnected");
    }
    if simulated {
        return tr!("manager.virtual");
    }
    match side.link() {
        Some(Link::Cable) => tr!("battery.cable"),
        Some(Link::Radio) => "RF",
        Some(Link::Bluetooth) => tr!("special.bluetooth"),
        None => tr!("battery.connected"),
    }
}

pub fn cards(p: &Palette, session: &crate::app::State, sides: &[Side]) -> El {
    let names: &[(&str, &str)] = if sides.len() == 1 {
        &[("Keyboard", tr!("manager.keyboard"))]
    } else {
        &[
            ("Left half", tr!("battery.left_half")),
            ("Right half", tr!("battery.right_half")),
        ]
    };
    let sides = names.iter().zip(sides).enumerate();
    let cards = row()
        .gap(10.)
        .w_full()
        .children(sides.map(|(index, ((id, name), side))| {
            let battery = Gauge::new(p, session.ready().and_then(|kb| kb.layout), side);
            let link = status(side, session.simulated());
            let charging = battery.level.is_some() && side.status == Some(1);
            let label = if charging {
                tr!(
                    "battery.battery_label_charging",
                    battery_label = battery.label()
                )
            } else {
                battery.label()
            };
            let detail = format!("{name} · {link} · {label}");
            let heading = row()
                .gap(6.)
                .items_center()
                .flex_wrap()
                .justify_between()
                .child(text(*name).font(theme::STRONG).color(p.text))
                .children((!session.simulated() || !side.connected).then(|| {
                    text(link).font(theme::SMALL).color(if side.connected {
                        p.good
                    } else {
                        p.muted
                    })
                }));
            col()
                .key(format!("side/{}/{id}", session.id))
                .label(detail.clone())
                .help(battery.hint(session, index, detail))
                .gap(6.)
                .padding(10.)
                .flex_basis(0.)
                .grow(1.)
                .min_w(0.)
                .radius(theme::RADIUS)
                .fill(p.raised)
                .child(heading)
                .child(
                    row()
                        .items_center()
                        .gap(6.)
                        .child(battery.icon())
                        .child(text(label).font(theme::SMALL).color(p.soft).shrink().wrap()),
                )
        }));
    if !session.needs_link_refresh() {
        return cards;
    }
    let id = session.id;
    col().gap(6.).w_full().child(cards).child(
        controls::outline(
            p,
            format!("refresh-links/{id}"),
            tr!("battery.refresh_status"),
            !session.flash.busy(),
            move |s| {
                s.route(id, |session| session.refresh_links());
            },
        )
        .help(tr!(
            "battery.this_firmware_only_sends_battery_changes_refresh"
        )),
    )
}

pub struct Gauge {
    level: Option<u8>,
    ink: Color,
    full: bool,
    switch_off: bool,
}

impl Gauge {
    pub fn new(p: &Palette, board: Option<&keyboards::Keyboard>, side: &Side) -> Self {
        let switch_off = board.is_some_and(|b| {
            b.battery_reading().switch_off(
                side.link() == Some(config_protocol::Link::Cable),
                side.status,
                side.level,
            )
        });
        let measured = side.level.filter(|&n| side.connected && n <= 100);
        let full = measured.is_some() && side.status == Some(2) && !switch_off;
        let level = if switch_off {
            None
        } else if full {
            Some(100)
        } else {
            measured
        };
        let ink = match level {
            Some(n @ 0..=50) => p.bad.mix(p.warn, f32::from(n) / 50.),
            Some(n) => p.warn.mix(p.battery_full, f32::from(n - 50) / 50.),
            None => p.muted,
        };
        Self {
            level,
            ink,
            full,
            switch_off,
        }
    }

    pub fn label(&self) -> String {
        if self.switch_off {
            return tr!("battery.check_battery_switch").into();
        }
        if self.full {
            return tr!("battery.full").into();
        }
        self.level.map_or_else(
            || tr!("battery.no_battery_reading").into(),
            |n| format!("{n}%"),
        )
    }

    pub fn hint(&self, session: &crate::app::State, index: usize, label: String) -> String {
        let mv = session.ready().map_or(0, |kb| kb.millivolts[index]);
        if self.level.is_some() && mv != 0 {
            format!("{label} · {}.{:03} V", mv / 1000, mv % 1000)
        } else {
            label
        }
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
                None,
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

#[test]
fn full_charge_takes_priority_over_a_stale_level() {
    use crate::ui::theme::Theme;
    let p = Theme::Dark.palette(false);
    let mut side = Side {
        connected: true,
        level: Some(20),
        status: Some(2),
        ..Side::default()
    };
    let full = Gauge::new(&p, None, &side);
    assert_eq!(full.label(), "Full");
    assert_eq!(full.level, Some(100));
    side.connected = false;
    assert_eq!(Gauge::new(&p, None, &side).level, None);
    side.connected = true;
    side.level = None;
    assert_eq!(Gauge::new(&p, None, &side).label(), "No battery reading");
    side.level = Some(20);
    side.status = Some(0);
    assert_eq!(Gauge::new(&p, None, &side).label(), "20%");
}

#[test]
fn full_with_one_percent_on_cable_asks_for_the_battery_switch() {
    use crate::ui::theme::Theme;
    let p = Theme::Dark.palette(false);
    let ordinary = Side {
        connected: true,
        device: 1,
        level: Some(1),
        status: Some(2),
        ..Side::default()
    };
    assert_eq!(
        Gauge::new(&p, keyboards::find("example", "corne-42"), &ordinary).label(),
        "Full"
    );
    let label = |device, level, status| {
        Gauge::new(
            &p,
            Some(&keyboards::DYGMA_DEFY),
            &Side {
                connected: true,
                device,
                level: Some(level),
                status: Some(status),
                ..Side::default()
            },
        )
        .label()
    };
    for device in [1, 2] {
        assert_eq!(label(device, 1, 2), "Check battery switch");
        assert_eq!(label(device, 100, 2), "Full");
        assert_eq!(label(device, 1, 1), "1%");
        assert_eq!(label(device, 1, 0), "1%");
    }
    assert_eq!(label(3, 1, 0), "1%");
    assert_eq!(label(3, 1, 2), "Full");
}
