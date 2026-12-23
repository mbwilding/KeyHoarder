use dygma_protocol::Side::{Left, Right};
use dygma_split_link::{Matrix, ScanMatrix};
use keyboard_engine::{
    keyboard::{Keyboard, Output},
    layout::{Action, Layer, default_keys},
    lighting::Direction::{Next, Previous},
};

fn scan(k: &mut Keyboard, m: &Matrix) -> Vec<Output> {
    let mut reports = Vec::new();
    k.scan(m, |report| reports.push(report));
    reports
}

fn keyboard(prefix: &[u8]) -> Output {
    let mut bytes = [0; 30];
    bytes[..prefix.len()].copy_from_slice(prefix);
    Output::Keyboard(bytes)
}

#[test]
fn release_then_modifier_then_press() {
    let mut k = Keyboard::default();
    let mut m = Matrix::default();
    m.update(Left, [0, 2, 0, 0, 0]);
    m.update(Right, [0, 0, 0, 1, 0]);
    let shift = keyboard(&[1, 0x20]);
    assert_eq!(scan(&mut k, &m), [shift, keyboard(&[1, 0x20, 0, 0, 0x10])]);
    assert!(scan(&mut k, &m).is_empty());
    m.release(Right);
    m.update(Left, [0, 0, 2, 0, 0]);
    assert_eq!(
        scan(&mut k, &m),
        [shift, keyboard(&[1]), keyboard(&[1, 0, 0x10])]
    );
}

#[test]
fn held_keys_keep_their_original_usage_through_layer_changes() {
    let mut k = Keyboard::default();
    let mut m = Matrix::default();
    m.update(Left, [2, 0, 0, 0, 0]);
    assert_eq!(scan(&mut k, &m), [keyboard(&[1, 0, 0, 0, 0, 0x40])]);
    k.move_to(2, |_| {});
    assert!(scan(&mut k, &m).is_empty());
    m.release(Left);
    assert_eq!(scan(&mut k, &m), [keyboard(&[1])]);
    m.update(Left, [2, 0, 0, 0, 0]);
    let mut f1 = [0; 30];
    f1[0] = 1;
    f1[9] = 4;
    assert_eq!(scan(&mut k, &m), [Output::Keyboard(f1)]);
    let mut layers = Vec::new();
    k.move_to(0, |event| layers.push(event));
    assert_eq!(layers, [Output::Layer(0)]);
    assert_eq!(k.layer(), Layer::Qwerty);
}

#[test]
fn volume_and_effect_actions_stay_out_of_keyboard_report() {
    let mut k = Keyboard::default();
    let mut m = Matrix::default();
    let mut map = default_keys();
    map[22] = map[181];
    map[38] = map[197];
    map[76] = Action::NextEffect.code();
    k.configure_keymap(&map);
    m.update(Left, [0, 64, 64, 0, 0]);
    m.update(Right, [0, 0, 0, 0, 8]);
    assert_eq!(
        scan(&mut k, &m),
        [
            Output::Effect(Next),
            Output::Consumer([3, 0xe9, 0, 0xea, 0, 0, 0, 0, 0])
        ]
    );
    assert!(scan(&mut k, &m).is_empty());
    m.release(Left);
    assert_eq!(
        scan(&mut k, &m),
        [Output::Consumer([3, 0, 0, 0, 0, 0, 0, 0, 0])]
    );
}

#[test]
fn effect_keys_use_both_shifts_from_the_completed_scan() {
    for (key, normal, reversed) in [(0x4300, Next, Previous), (0x4301, Previous, Next)] {
        let mut k = Keyboard::default();
        let mut map = [0; 800];
        map[..4].copy_from_slice(&[key, 0xe1, 0xe5, 0xe0]);
        k.configure_keymap(&map);
        let mut m = Matrix::default();
        for (bits, modifier, direction) in [
            (3, 2, reversed),
            (5, 32, reversed),
            (7, 34, reversed),
            (9, 1, normal),
        ] {
            m.update(Left, [bits, 0, 0, 0, 0]);
            assert_eq!(
                scan(&mut k, &m),
                [Output::Effect(direction), keyboard(&[1, modifier])]
            );
            assert!(scan(&mut k, &m).is_empty());
            m.update(Left, [bits ^ 1, 0, 0, 0, 0]);
            assert!(scan(&mut k, &m).is_empty());
            m.update(Left, [1, 0, 0, 0, 0]);
            assert_eq!(scan(&mut k, &m), [Output::Effect(normal), keyboard(&[1])]);
            m.release(Left);
            assert!(scan(&mut k, &m).is_empty());
        }
    }
}

#[test]
fn only_the_last_effect_press_in_a_scan_is_applied() {
    let mut k = Keyboard::default();
    let mut map = [0; 800];
    map[..2].copy_from_slice(&[0x4300, 0x4301]);
    k.configure_keymap(&map);
    let mut m = Matrix::default();
    m.update(Left, [3, 0, 0, 0, 0]);
    assert_eq!(scan(&mut k, &m), [Output::Effect(Previous)]);
    m.update(Left, [2, 0, 0, 0, 0]);
    assert!(scan(&mut k, &m).is_empty());
    m.update(Left, [3, 0, 0, 0, 0]);
    assert_eq!(scan(&mut k, &m), [Output::Effect(Next)]);
}

#[test]
fn rollover_and_reconnect_ignore_unused_positions() {
    let mut k = Keyboard::default();
    let mut m = Matrix::default();
    m.update(Left, [0xff, 0x80, 0x80, 0xc0, 0]);
    let seven = keyboard(&[1, 0, 0, 0, 0, 0xc0, 0x07, 0x22]);
    assert_eq!(scan(&mut k, &m), [seven]);
    let mut reports = Vec::new();
    k.reconnect(|report| reports.push(report));
    assert_eq!(
        reports,
        [
            keyboard(&[1]),
            Output::Consumer([3, 0, 0, 0, 0, 0, 0, 0, 0])
        ]
    );
    assert_eq!(scan(&mut k, &m), [seven]);
}

#[test]
fn dense_scan_services_each_group_without_emitting_partial_keyboard_reports() {
    let mut matrix = Matrix::default();
    matrix.update(Left, [0xff; 5]);
    matrix.update(Right, [0xff; 5]);
    let mut k = Keyboard::default();
    let mut map = [4; 800];
    map[0] = 0x5ce9;
    k.configure_keymap(&map);
    let mut emitted = Vec::new();
    let checks = core::cell::Cell::new(0);
    k.scan_rows(
        matrix.rows(),
        || checks.set(checks.get() + 1),
        |report| {
            if matches!(report, Output::Keyboard(_) | Output::Consumer(_)) {
                assert_eq!(checks.get(), 10);
            }
            emitted.push(report);
        },
    );
    assert_eq!(checks.get(), 10);
    let mut other = Keyboard::default();
    other.configure_keymap(&map);
    assert_eq!(emitted, scan(&mut other, &matrix));
}
