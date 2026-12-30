use super::*;
use keyboard_screens::{DisplayMode, Kind, Layout, Screens};

fn setup() -> State {
    let mut s = State::new();
    s.connect_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
    s.go(Page::Screens);
    s
}

fn screens(s: &State) -> Screens {
    s.ready().unwrap().screens.unwrap()
}

#[test]
fn drag_move_cancel_resize_and_save_round_trip() {
    let mut rt = runtime(setup());
    let factory = Screens::factory(DisplayMode::Dark);
    assert_eq!(screens(&rt.state), factory);
    let (x, y) = rt.find("screen/0/widget/4").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 12., y);
    settle(&mut rt);
    rt.cancel_pointer();
    settle(&mut rt);
    assert_eq!(screens(&rt.state), factory);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 12., y);
    settle(&mut rt);
    rt.pointer_up(x + 12., y);
    settle(&mut rt);
    assert!(screens(&rt.state).layouts[0].widgets[4].unwrap().x > 12);
    click(&mut rt, "screen/size/3");
    click(&mut rt, "screen/invert");
    click(&mut rt, "screen/Light");
    click(&mut rt, "screen/1/power");
    let result = screens(&rt.state);
    let w = result.layouts[0].widgets[4].unwrap();
    assert!(w.inverted);
    assert_eq!(w.scale, 3);
    assert_eq!(result.layouts[0].mode, DisplayMode::Light);
    assert!(!result.layouts[1].enabled);
    rt.state.save();
    rt.state.reload();
    assert_eq!(screens(&rt.state), result);
    rt.state.set_screen(1, factory.layouts[1]);
    rt.state.discard();
    assert_eq!(screens(&rt.state), result);
}

#[test]
fn palette_drop_and_reset_are_per_screen() {
    let mut rt = sized(setup(), (1360., 1300.));
    click(&mut rt, "screen/1/select");
    assert!(rt.find("screen/add/LayerName").is_none());
    click(&mut rt, "screen/clear");
    let (sx, sy) = rt.find("screen/add/Logo").unwrap();
    let (x, y) = rt.find("screen/1/canvas").unwrap();
    rt.pointer_down(sx, sy);
    rt.pointer_move(sx + 20., sy);
    settle(&mut rt);
    rt.pointer_move(x, y);
    settle(&mut rt);
    rt.pointer_up(x, y);
    settle(&mut rt);
    let result = screens(&rt.state);
    assert_eq!(
        result.layouts[1].widgets[0],
        Some(Kind::Logo.widget(5, 53, 1))
    );
    assert_eq!(result.layouts[0], Layout::factory(false, DisplayMode::Dark));
    click(&mut rt, "screen/reset");
    assert_eq!(screens(&rt.state), Screens::factory(DisplayMode::Dark));
}

#[test]
fn only_display_capable_firmware_offers_screens() {
    let s = connected();
    let rt = runtime(s);
    assert!(rt.find("nav/Screens").is_none());
    for (width, height) in [(1360., 900.), (820., 700.), (390., 800.), (320., 640.)] {
        let mut state = State::new();
        state.connect_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
        let mut rt = sized(state, (width, height));
        click(&mut rt, "nav/Screens");
        assert_eq!(rt.state.page, Page::Screens);
        for key in ["screen/page/Setup", "screen/preview/Bluetooth"] {
            let [x, _, w, _] = rt.presented(key).unwrap().0;
            assert!(x + w <= width, "{width} {key} {x} {w}");
        }
        let [x, _, w, h] = rt.presented("screen/1/canvas").unwrap().0;
        assert!(x + w <= width, "{width} {x} {w}");
        assert!((w / h - 68. / 160.).abs() < 0.01);
    }
}

#[test]
fn preview_overrides_the_usb_host_without_writing_to_the_keyboard() {
    let mut s = setup();
    let (worker, queue) = crate::device::native::Worker::queued();
    s.port = Port::Native(worker);
    let mut rt = runtime(s);
    let job = queue.try_recv().unwrap();
    assert_eq!(
        protocol::decode(&job.message),
        Some(Request::ReadScreenStatus)
    );
    let mut buf = [0; MAX_MESSAGE];
    let status = Response::ScreenStatus(protocol::ScreenStatus {
        signal: Some(74),
        synchronised: true,
        ..Default::default()
    });
    let bytes = protocol::encode(&status, &mut buf).unwrap();
    (job.then)(&mut rt.state, Ok(bytes.to_vec()));
    settle(&mut rt);
    let label_x = |rt: &Runtime<State>| rt.find("screen/0/widget/0").unwrap().0;
    let usb = label_x(&rt);
    let right = rt.find("screen/1/widget/0");
    click(&mut rt, "screen/preview/Bluetooth");
    assert!(label_x(&rt) < usb);
    assert_eq!(rt.find("screen/1/widget/0"), right);
    click(&mut rt, "screen/preview/Live");
    assert_eq!(label_x(&rt), usb);
    assert!(!rt.state.ready().unwrap().dirty);
    for job in queue.try_iter() {
        assert_eq!(
            protocol::decode(&job.message),
            Some(Request::ReadScreenStatus)
        );
    }
}

#[test]
fn bluetooth_preview_lets_you_move_and_save_only_the_bars() {
    let mut rt = runtime(setup());
    let mut expected = screens(&rt.state);
    let label = rt.find("screen/0/widget/0").unwrap();
    click(&mut rt, "screen/preview/Usb");
    assert!(rt.find("screen/0/widget/0").unwrap().0 > label.0);
    click(&mut rt, "screen/preview/Bluetooth");
    assert_eq!(rt.find("screen/0/widget/0").unwrap(), label);
    let (x, y) = rt.find("screen/0/widget/12").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x - 12., y);
    settle(&mut rt);
    rt.pointer_up(x - 12., y);
    settle(&mut rt);
    let bars = screens(&rt.state).layouts[0].widgets[12].unwrap();
    assert_eq!(bars.kind, Kind::Bars);
    assert!(bars.x < 38);
    expected.layouts[0].widgets[12] = Some(bars);
    click(&mut rt, "screen/preview/Live");
    click(&mut rt, "screen/page/Bluetooth");
    assert!(rt.find("screen/preview/Bluetooth").is_none());
    rt.state.save();
    rt.state.reload();
    assert_eq!(screens(&rt.state), expected);
}

#[test]
fn top_bar_opens_screens_and_imported_gif_survives_a_reload() {
    use image::{Delay, Frame, Rgba, RgbaImage, codecs::gif::GifEncoder};
    let mut state = State::new();
    state.connect_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
    let mut rt = runtime(state);
    click(&mut rt, "nav/Screens");
    assert_eq!(rt.state.page, Page::Screens);
    assert!(rt.find("prefs-tab/Keys").is_none());
    click(&mut rt, "screen/1/select");
    let path =
        std::env::temp_dir().join(format!("screen-{}-{}.gif", std::process::id(), rt.state.id));
    {
        let mut output = GifEncoder::new(std::fs::File::create(&path).unwrap());
        for value in [0, 255] {
            output
                .encode_frame(Frame::from_parts(
                    RgbaImage::from_pixel(20, 20, Rgba([value, value, value, 255])),
                    0,
                    0,
                    Delay::from_numer_denom_ms(150, 1),
                ))
                .unwrap();
        }
    }
    click(&mut rt, "screen/import");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    settle(&mut rt);
    std::fs::remove_file(&path).unwrap();
    let expected = screens(&rt.state);
    let right = expected.layouts[1];
    assert_eq!(right.widgets[3].unwrap().kind, Kind::Picture);
    assert_eq!(right.media.frames(), 2);
    assert!(right.animated());
    let mut a = crate::device::display::Frame::WHITE;
    let mut b = crate::device::display::Frame::WHITE;
    let view = crate::device::display::View::Right {
        signal_percent: None,
        level: None,
        millivolts: 0,
        usb: false,
    };
    view.render_layout(&mut a, &right, 0);
    view.render_layout(&mut b, &right, 150);
    assert!(a != b);
    click(&mut rt, "nav/Layout");
    rt.state.save();
    rt.state.reload();
    assert_eq!(screens(&rt.state), expected);
}

#[test]
fn dropping_a_picture_targets_the_half_under_the_pointer() {
    use image::{Rgba, RgbaImage};
    let mut rt = runtime(setup());
    let original = screens(&rt.state);
    let path =
        std::env::temp_dir().join(format!("screen-{}-{}.png", std::process::id(), rt.state.id));
    RgbaImage::from_fn(40, 80, |x, _| Rgba([0, 0, 0, if x < 20 { 255 } else { 0 }]))
        .save(&path)
        .unwrap();
    for (side, index) in [(1, 3), (0, 11)] {
        let at = rt.find(&format!("screen/{side}/canvas")).unwrap();
        rt.drop_files(vec![path.clone()], Some(at));
        settle(&mut rt);
        let layout = screens(&rt.state).layouts[side];
        assert_eq!(layout.widgets[index].unwrap().kind, Kind::Picture);
        assert_eq!(layout.media.frames(), 1);
        assert!(layout.media.pixel(0));
        assert!(!layout.media.pixel(usize::from(layout.media.width()) - 1));
        click(&mut rt, "screen/size/5");
        let widget = screens(&rt.state).layouts[side].widgets[index].unwrap();
        assert_eq!(widget.size(), (68, 160));
        assert_eq!((widget.x, widget.y), (0, 0));
        click(&mut rt, "screen/remove");
        assert_eq!(
            screens(&rt.state).layouts[side].media,
            keyboard_screens::Media::EMPTY
        );
        click(&mut rt, "screen/reset");
        assert_eq!(screens(&rt.state), original);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn strip_has_independent_hit_targets_and_logo_resizes_without_moving_other_components() {
    let mut rt = runtime(setup());
    let original = screens(&rt.state);
    click(&mut rt, "screen/0/widget/0");
    assert_eq!(rt.state.ui.screen.selected, Some(0));
    click(&mut rt, "screen/0/widget/12");
    assert_eq!(rt.state.ui.screen.selected, Some(12));
    click(&mut rt, "screen/0/widget/13");
    assert_eq!(rt.state.ui.screen.selected, Some(13));
    click(&mut rt, "screen/remove");
    let mut expected = original;
    expected.layouts[0].widgets[13] = None;
    assert_eq!(screens(&rt.state), expected);
    click(&mut rt, "screen/1/widget/3");
    let (x, y) = rt.find("screen/1/resize").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x - 54., y - 48.);
    settle(&mut rt);
    assert_eq!(screens(&rt.state), expected);
    rt.pointer_up(x - 54., y - 48.);
    settle(&mut rt);
    let logo = screens(&rt.state).layouts[1].widgets[3].unwrap();
    assert_eq!(logo.size(), (40, 37));
    expected.layouts[1].widgets[3] = Some(logo);
    assert_eq!(screens(&rt.state), expected);
    rt.state.save();
    rt.state.reload();
    assert_eq!(screens(&rt.state), expected);
}

#[test]
fn compose_custom_screens_and_restore_only_the_selected_one() {
    use keyboard_screens::Page as Screen;
    let mut rt = sized(setup(), (1360., 1040.));
    let initial = screens(&rt.state);
    click(&mut rt, "screen/page/Bluetooth");
    click(&mut rt, "screen/0/widget/4");
    click(&mut rt, "screen/slot/3");
    assert_eq!(
        screens(&rt.state).layouts[0].page(Screen::Bluetooth)[4]
            .unwrap()
            .slot,
        3
    );
    click(&mut rt, "screen/page/Startup");
    click(&mut rt, "screen/clear");
    click(&mut rt, "screen/add/Text");
    click(&mut rt, "screen/text");
    press(
        &mut rt,
        rune::Key::Command('a'),
        rune::Mods {
            cmd: true,
            ..Default::default()
        },
    );
    rt.paste("MY BOARD");
    settle(&mut rt);
    let layout = screens(&rt.state).layouts[0];
    assert_eq!(
        layout.page(Screen::Startup)[0].unwrap().caption(),
        b"MY BOARD"
    );
    click(&mut rt, "screen/page/Setup");
    click(&mut rt, "screen/1/select");
    click(&mut rt, "screen/clear");
    click(&mut rt, "screen/add/Rectangle");
    click(&mut rt, "screen/outline");
    click(&mut rt, "screen/width");
    let expected = screens(&rt.state);
    let rect = expected.layouts[1].page(Screen::Setup)[0].unwrap();
    assert_eq!(rect.kind, Kind::Outline);
    assert!(rect.size().0 < 68);
    for (i, l) in expected.layouts.iter().enumerate() {
        assert_eq!(l.widgets, initial.layouts[i].widgets);
    }
    assert_eq!(expected.layouts[0], layout);
    rt.state.save();
    rt.state.reload();
    assert_eq!(screens(&rt.state), expected);
    settle(&mut rt);
    click(&mut rt, "screen/reset");
    assert_eq!(screens(&rt.state).layouts[1], initial.layouts[1]);
    assert_eq!(screens(&rt.state).layouts[0], layout);
}
