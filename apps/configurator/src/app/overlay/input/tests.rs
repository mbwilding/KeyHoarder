use super::*;
use crate::app::State;

fn always(calculation: Calculation) -> Speed {
    Speed {
        mode: SpeedMode::Always,
        calculation,
        ..Default::default()
    }
}

fn timed(start: Instant, millis: u64) -> Instant {
    start + Duration::from_millis(millis)
}

fn type_for(meter: &mut speed::Meter, start: Instant, speed: Speed, seconds: u64) {
    for i in 0..seconds * 5 {
        meter.press(timed(start, i * 200), speed);
    }
}

#[test]
fn rolling_speed_has_a_bounded_warmup_and_exact_window() {
    let start = Instant::now();
    for window in 3..=10 {
        let options = Speed {
            window,
            history: 30,
            ..always(Calculation::Continuous)
        };
        let mut meter = speed::Meter::default();
        meter.press(start, options);
        assert_eq!(meter.graph(start, options).unwrap().wpm, 12);
        for i in 1..50 {
            meter.press(timed(start, i * 200), options);
        }
        let graph = meter.graph(timed(start, 10000), options).unwrap();
        assert_eq!(graph.points.len(), 120);
        assert_eq!(graph.wpm, 60);
        assert_eq!(graph.points.last(), Some(&Some(60)));
        let idle = timed(start, 20_000);
        assert_eq!(meter.graph(idle, options).unwrap().wpm, 0);
        assert_eq!(meter.wake(idle, options), None);
    }
}

#[test]
fn distinct_pause_behaviours_and_no_ticks_at_rest() {
    let start = Instant::now();
    for mode in [
        Calculation::Bursts,
        Calculation::Continuous,
        Calculation::Active,
    ] {
        let mut meter = speed::Meter::default();
        let options = always(mode);
        type_for(&mut meter, start, options, 5);
        let first = meter.graph(timed(start, 5_000), options).unwrap();
        let idle = timed(start, 25_000);
        let paused = meter.graph(idle, options).unwrap();
        assert_eq!(meter.wake(idle, options), None);
        match mode {
            Calculation::Bursts => assert_eq!(paused.points.last(), Some(&None)),
            Calculation::Continuous => assert_eq!(paused.points.last(), Some(&Some(0))),
            Calculation::Active => assert_eq!(paused, first),
        }
        type_for(&mut meter, idle, options, 1);
        let after = meter.graph(timed(idle, 1000), options).unwrap();
        match mode {
            Calculation::Bursts => {
                assert_eq!(after.wpm, 60);
                assert!(
                    after
                        .points
                        .ends_with(&[None, Some(24), Some(36), Some(48), Some(60)])
                );
            }
            Calculation::Continuous => assert_eq!(after.wpm, 12),
            Calculation::Active => assert!(after.points.iter().rev().take(20).all(Option::is_some)),
        }
    }
}

#[test]
fn typing_trigger_counts_recent_presses_and_expires_on_deadline() {
    let start = Instant::now();
    let mut meter = speed::Meter::default();
    let options = Speed {
        mode: SpeedMode::Typing,
        threshold: 3,
        idle: 4,
        ..Speed::default()
    };
    for ms in [0, 2500, 2600] {
        let at = timed(start, ms);
        meter.press(at, options);
        assert!(meter.graph(at, options).is_none());
        assert_eq!(meter.wake(at, options), None);
    }
    let at = timed(start, 2700);
    meter.press(at, options);
    assert!(meter.graph(at, options).is_some());
    assert_eq!(meter.wake(at, options), Some(Duration::from_millis(50)));
    assert_eq!(
        meter.wake(timed(at, 3500), options),
        Some(Duration::from_millis(500))
    );
    assert!(meter.graph(timed(at, 4000), options).is_none());
    assert!(meter.wake(timed(at, 4000), options).is_none());
    meter.press(timed(at, 6000), options);
    assert!(meter.graph(timed(at, 6000), options).is_none());
}

#[test]
fn graph_batches_presses_and_keeps_a_full_window_before_long_histories() {
    let start = Instant::now();
    let speed = Speed {
        history: 120,
        window: 10,
        ..always(Calculation::Continuous)
    };
    let mut meter = speed::Meter::default();
    assert_eq!(meter.graph(start, speed).unwrap().wpm, 0);
    meter.press(start, speed);
    assert_eq!(meter.graph(start, speed).unwrap().wpm, 12);
    meter.press(timed(start, 100), speed);
    assert_eq!(meter.graph(timed(start, 100), speed).unwrap().wpm, 12);
    assert_eq!(meter.graph(timed(start, 250), speed).unwrap().wpm, 24);
    type_for(&mut meter, timed(start, 1000), speed, 300);
    let graph = meter.graph(timed(start, 301_000), speed).unwrap();
    assert_eq!(graph.points, vec![Some(60); 480]);
}

fn board(codes: &[u16]) -> Keyboard {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
    let mut kb = s.kb.take().unwrap();
    kb.keys[..codes.len()].copy_from_slice(codes);
    kb
}

fn send(input: &mut Input, kb: &mut Keyboard, now: Instant, positions: &[usize], keys: Keys) {
    let mut held = [0; KEY_BYTES];
    for &pos in positions {
        let (byte, bit) = config_protocol::key_bit(kb.device.rows, kb.device.columns, pos).unwrap();
        held[byte] |= bit;
    }
    input.update(kb, held, now, always(Calculation::Bursts), keys);
    kb.held = held;
}

#[test]
fn shortcuts_merge_modifiers_and_expire_after_release() {
    let now = Instant::now();
    let keys = Keys {
        mode: KeyMode::Shortcuts,
        limit: 3,
        ..Keys::default()
    };
    let mut input = Input::default();
    let mut kb = board(&[224, 225, 19, 40, 4]);
    send(&mut input, &mut kb, now, &[0], keys);
    assert_eq!(input.keys(now, keys).unwrap()[0], [224]);
    send(&mut input, &mut kb, now, &[0, 1], keys);
    assert_eq!(input.keys(now, keys).unwrap(), [[224, 225]]);
    send(&mut input, &mut kb, now, &[0, 1, 2], keys);
    assert_eq!(input.keys(now, keys).unwrap(), [[224, 225, 19]]);
    assert!(input.last_typing().is_none());
    let released = timed(now, 3000);
    assert_eq!(input.keys(released, keys).unwrap()[0], [224, 225, 19]);
    send(&mut input, &mut kb, released, &[], keys);
    send(&mut input, &mut kb, released, &[3], keys);
    assert_eq!(input.keys(released, keys).unwrap()[1], [40]);
    send(&mut input, &mut kb, released, &[4], keys);
    assert_eq!(input.last_typing(), Some(released));
    assert_eq!(input.keys(released, keys).unwrap().len(), 2);
    assert_eq!(
        input.wake(released, Speed::default(), keys),
        Some(Duration::from_secs(2))
    );
    let expired = timed(released, 2000);
    input.expire(expired, keys);
    assert!(input.keys(expired, keys).is_none());
    assert!(input.last_key().is_none());
    assert!(input.wake(expired, Speed::default(), keys).is_none());
}

#[test]
fn typing_counts_only_new_printable_presses_on_the_active_layer() {
    let now = Instant::now();
    let mut kb = board(&[
        4,
        5,
        kc::key(6, kc::CTRL),
        44,
        55,
        89,
        80,
        kc::MACRO,
        hid_reports::names::OVERLAY,
        kc::AUTOSHIFT + 30,
    ]);
    let positions = kb.positions();
    kb.keys[positions..positions + 10].fill(kc::TRANSPARENT);
    kb.keys[positions + 1] = 42;
    kb.active_layer = Some(1);
    let mut input = Input::default();
    let keys = Keys {
        mode: KeyMode::All,
        limit: 3,
        ..Keys::default()
    };
    let down: Vec<usize> = (0..10).collect();
    send(&mut input, &mut kb, now, &down, keys);
    send(&mut input, &mut kb, timed(now, 100), &down, keys);
    send(&mut input, &mut kb, timed(now, 200), &[], keys);
    let graph = input
        .speed(timed(now, 1000), always(Calculation::Bursts))
        .unwrap();
    assert_eq!(graph.wpm, 60);
    assert_eq!(input.keys(now, keys).unwrap().len(), 3);
    assert_eq!(input.keys(now, keys).unwrap()[0], [80]);
    input.clear_speed();
    input.clear_keys();
    assert_eq!(input.last_typing(), None);
    assert_eq!(input.last_key(), None);
}

#[test]
fn tap_hold_and_disabled_views_do_not_count_modifiers_or_releases() {
    let now = Instant::now();
    let mut kb = board(&[kc::tap_hold_modifier(0, 4), 6]);
    let mut input = Input::default();
    let keys = Keys {
        mode: KeyMode::All,
        ..Keys::default()
    };
    send(&mut input, &mut kb, now, &[0], keys);
    assert!(input.last_typing().is_none());
    send(&mut input, &mut kb, timed(now, 400), &[0, 1], keys);
    assert_eq!(input.keys(timed(now, 400), keys).unwrap()[0], [224, 6]);
    send(&mut input, &mut kb, timed(now, 420), &[], keys);
    assert!(input.last_typing().is_none());
    send(&mut input, &mut kb, timed(now, 500), &[0], keys);
    send(&mut input, &mut kb, timed(now, 530), &[], keys);
    assert_eq!(input.keys(timed(now, 530), keys).unwrap()[0], [4]);
    assert_eq!(input.last_typing(), Some(timed(now, 530)));
    let mut disabled = Input::default();
    disabled.update(
        &kb,
        [255; KEY_BYTES],
        now,
        Speed::default(),
        Keys::default(),
    );
    assert!(disabled.last_key().is_none());
    assert!(disabled.last_typing().is_none());
}

#[test]
fn history_keeps_the_newest_combinations_and_releases_them_independently() {
    let now = Instant::now();
    let mut kb = board(&[4, 5, 6, 7]);
    let mut input = Input::default();
    let mut keys = Keys {
        mode: KeyMode::All,
        limit: 3,
        ..Keys::default()
    };
    send(&mut input, &mut kb, now, &[0, 1], keys);
    send(&mut input, &mut kb, timed(now, 100), &[1, 2], keys);
    send(&mut input, &mut kb, timed(now, 200), &[1, 3], keys);
    send(&mut input, &mut kb, timed(now, 400), &[1], keys);
    assert_eq!(input.keys(timed(now, 400), keys).unwrap(), [[5], [6], [7]]);
    input.expire(timed(now, 2200), keys);
    assert_eq!(input.keys(timed(now, 2200), keys).unwrap(), [[5], [7]]);
    keys.limit = 1;
    input.expire(timed(now, 2250), keys);
    assert_eq!(input.keys(timed(now, 2250), keys).unwrap(), [[7]]);
    input.expire(timed(now, 2400), keys);
    assert_eq!(input.last_key(), None);
}
