use defy_core::{
    Matrix,
    keyboard::{Keyboard, Output},
    layout::Layer,
};
use defy_protocol::Side::{Left, Right};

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
    m.update(Right, [0, 0, 1, 1, 0]);
    let shift = keyboard(&[1, 0x20]);
    assert_eq!(scan(&mut k, &m), [shift, keyboard(&[1, 0x20, 0, 0, 0x10])]);
    m.update(Right, [0, 0, 0, 1, 0]);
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
    k.set_layer(Layer::Numpad);
    assert!(scan(&mut k, &m).is_empty());
    m.release(Left);
    assert_eq!(scan(&mut k, &m), [keyboard(&[1])]);
    m.update(Left, [2, 0, 0, 0, 0]);
    let mut f1 = [0; 30];
    f1[0] = 1;
    f1[9] = 4;
    assert_eq!(scan(&mut k, &m), [Output::Keyboard(f1)]);
    m.update(Right, [0, 0, 0, 0, 16]);
    assert!(scan(&mut k, &m).is_empty());
    assert_eq!(k.layer(), Layer::Qwerty);
}

#[test]
fn volume_and_effect_actions_stay_out_of_keyboard_report() {
    let mut k = Keyboard::default();
    let mut m = Matrix::default();
    m.update(Left, [0, 64, 64, 0, 0]);
    m.update(Right, [0, 0, 0, 0, 8]);
    assert_eq!(
        scan(&mut k, &m),
        [
            Output::NextEffect,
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
fn rollover_and_reconnect_ignore_unused_positions() {
    let mut k = Keyboard::default();
    let mut m = Matrix::default();
    m.update(Left, [0xff, 0x80, 0x80, 0xc0, 0]);
    let seven = keyboard(&[1, 0, 0, 0, 0, 0xc0, 0x0f, 2]);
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
