use keyboard_engine::{
    hid::Key::*,
    keyboard::{Keyboard, Output},
    layout::{
        Action::{Key, None as No, Trans},
        default_code, default_palette,
    },
};
use keyboard_settings::{Configuration, Model};

#[test]
fn defy_defaults_use_kaleidoscope_key_codes() {
    assert_eq!(default_code(0), 0x29);
    assert_eq!(default_code(181), 0x5ce9);
    assert_eq!(default_code(197), 0x5cea);
    assert_eq!(default_code(38), 0x4300);
    assert_eq!(default_code(161), 0x3a);
    assert_eq!(default_code(76), 0xc00a);
    assert_eq!(default_code(115), 0x51);
    assert_eq!(default_code(240), No.code());
}

#[test]
fn defy_thumb_groups_follow_scanner_order() {
    let thumb = |column: usize| default_code(64 + column);
    assert_eq!(thumb(2), Key(Space).code());
    assert_eq!(thumb(1), 0x442a + 2);
    assert_eq!(thumb(8), hid_reports::names::BLUETOOTH_PAIRING);
    assert_eq!(thumb(15), 0xd25c);
    assert_eq!(default_code(80 + 64 + 12), Trans.code());
    assert_eq!(default_code(80 + 64 + 13), Key(Kp0).code());
}

#[test]
fn defy_base_has_two_unassigned_thumb_keys_and_ten_gaps() {
    assert_eq!((0..80).filter(|&i| default_code(i) != 0).count(), 68);
    assert_eq!([default_code(70), default_code(71)], [0; 2]);
    for layer in [0, 80] {
        assert_eq!(default_code(layer + 7), No.code());
        assert_eq!(default_code(layer + 3 * 16 + 9), No.code());
    }
}

#[test]
fn defy_lighting_defaults_come_from_the_manifest() {
    let palette = default_palette();
    assert_eq!(palette[..8], [255, 196, 0, 0, 0, 254, 24, 0]);
    let colors = keyboard_engine::lighting::ColorMap::factory();
    assert_eq!(
        [0, 70, 178 + 1, 2 * 178].map(|i| colors.get(i).unwrap()),
        [10, 4, 12, 4]
    );
}
#[test]
fn defy_factory_thumb_keys_send_the_greeting_and_editing_shortcuts() {
    fn reports(column: usize, held: impl Fn(u32) -> bool) -> Vec<(u8, usize)> {
        let mut keyboard = Keyboard::default();
        Configuration::new().apply_keyboard(&mut keyboard);
        let mut strokes = Vec::new();
        for now in 0..600 {
            keyboard.tick(now);
            let mut rows = [0; 5];
            if held(now) {
                rows[4] = 1 << column;
            }
            keyboard.scan_rows(
                rows,
                || {},
                |event| {
                    if let Output::Keyboard(report) = event {
                        for (i, &bits) in report[2..].iter().enumerate() {
                            if bits != 0 {
                                strokes.push((report[1], i * 8 + bits.trailing_zeros() as usize));
                            }
                        }
                    }
                },
            );
        }
        strokes
    }
    assert_eq!(reports(0, |t| t < 20), [(1, 6)]);
    assert_eq!(reports(0, |t| t < 300), [(1, 25)]);
    assert_eq!(reports(0, |t| t < 20 || (50..350).contains(&t)), [(3, 25)]);
    assert_eq!(reports(0, |t| t < 20 || (50..70).contains(&t)), [(1, 27)]);
    assert_eq!(
        reports(15, |t| t < 20),
        [
            (32, 11),
            (0, 8),
            (0, 28),
            (0, 54),
            (0, 44),
            (32, 7),
            (0, 28),
            (0, 10),
            (0, 16),
            (0, 4),
            (0, 23),
            (0, 8)
        ]
    );
}

#[test]
fn defy_navigation_is_one_shot_and_fkeys_is_momentary() {
    let mut keyboard = Keyboard::default();
    let mut scan = |time, second_row, thumbs| {
        keyboard.tick(time);
        keyboard.scan_rows([0, second_row, 0, 0, thumbs], || {}, |_| {});
        keyboard.top_layer()
    };
    assert_eq!(scan(0, 0, 1 << 12), 1);
    assert_eq!(scan(10, 0, 0), 1);
    assert_eq!(scan(50, 1 << 3, 0), 0);
    assert_eq!(scan(60, 0, 0), 0);
    assert_eq!(scan(100, 0, 2), 2);
    assert_eq!(scan(110, 0, 0), 0);
}

#[test]
fn a_live_edit_keeps_factory_fallthrough_on_navigation() {
    let mut keyboard = Keyboard::default();
    keyboard.activate(1, |_| {});
    let mut model = Model::default();
    model.set_keys(1, &[4]).unwrap();
    model.apply_keymap(&mut keyboard);
    let mut events = Vec::new();
    keyboard.scan_rows([0, 0, 0, 0, 4], || {}, |event| events.push(event));
    assert!(matches!(events.as_slice(), [Output::Keyboard(report)] if report[7] == 16));
}

#[test]
fn the_defy_is_registered() {
    use keyboards::{DYGMA_DEFY, find};
    let defy = find("dygma", "defy").unwrap();
    assert_eq!(defy.name, "Dygma Defy");
    assert_eq!((defy.usb_vendor, defy.usb_product), (0x35ef, 0x0012));
    assert_eq!(defy.usb_product_name(), "Defy");
    assert_eq!((defy.usb_manufacturer, defy.name), ("Dygma", "Dygma Defy"));
    assert_eq!((defy.positions(), defy.keys.len()), (80, 70));
    assert_eq!(defy.index(&defy.keys[69]), 79);
    assert!(defy.features.battery && defy.features.wireless && defy.features.chords);
    assert_eq!(defy.firmware[0].board, "neuron-wireless");
    assert_eq!(defy.firmware[0].features, ["device"]);
    assert_eq!(
        (defy.leds, defy.palette.len(), defy.strips.len()),
        (178, 16, 3)
    );
    assert_eq!((defy.keys[0].led, defy.keys[69].led), (Some(0), Some(62)));
    assert_eq!(defy.layers[1].name, "Navigation");
    assert_eq!(
        (defy.factory_code(0), defy.factory_code(76)),
        (0x29, 0xc00a)
    );
    assert_eq!(defy.factory_code(160), 0x35);
    assert_eq!(
        (defy.factory_color(70), defy.factory_color(178 + 70)),
        (4, 3)
    );
    assert_eq!(defy.factory_color(2 * 178), 4);
    assert_eq!(defy.palette[defy.factory_color(3 * 178) as usize], [0; 4]);
    assert_eq!(*defy, DYGMA_DEFY);
    assert!(find("dygma", "raise").is_none());
}
