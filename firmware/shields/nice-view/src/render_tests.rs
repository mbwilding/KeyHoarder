use super::*;

#[test]
fn current_firmware_and_legacy_backups_have_matching_defaults() {
    let mut old = Screens::factory(DisplayMode::Light);
    for (i, layout) in old.layouts.iter_mut().enumerate() {
        *layout = Layout::defaults(i == 1, DisplayMode::Light, true);
        let bytes = layout.encode();
        assert_eq!(Layout::decode(&bytes[..49], i == 1), Some(*layout));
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
