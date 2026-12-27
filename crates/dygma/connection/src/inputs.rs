pub type Inputs = keyboard_links::Inputs<{ dygma_protocol::ROWS }, 16>;

#[test]
fn rf_clears_missing_samples_and_resets_the_charge_filter_on_loss() {
    use crate::{hands::Hands, samples};
    use dygma_protocol::{BATTERY_UNAVAILABLE, Packet, Side};
    use dygma_split_link::wired::{BATTERY_LEVEL, BATTERY_STATUS};

    let mut inputs = Inputs::default();
    let mut hands = Hands::default();
    hands.connected(3, false);
    hands.connected(4, false);
    inputs.radio(&hands, [false; 2]);
    assert_eq!(inputs.telemetry().right.level, None);
    let send = |inputs: &mut Inputs, command, value| {
        samples::apply(
            Side::Right,
            &mut inputs.battery[1],
            Packet {
                command,
                device: 4,
                more: false,
                payload: &[value],
            },
        )
        .unwrap();
    };
    inputs.battery[0].level_sample(87, 3967);
    send(&mut inputs, BATTERY_LEVEL, 100);
    for _ in 0..4 {
        send(&mut inputs, BATTERY_STATUS, 1);
    }
    assert_eq!(inputs.telemetry().right.status, Some(1));
    send(&mut inputs, BATTERY_LEVEL, BATTERY_UNAVAILABLE);
    assert_eq!(inputs.telemetry().right.level, None);
    assert_eq!(inputs.telemetry().right.status, Some(1));
    send(&mut inputs, BATTERY_STATUS, BATTERY_UNAVAILABLE);
    send(&mut inputs, BATTERY_LEVEL, 100);
    for _ in 0..3 {
        send(&mut inputs, BATTERY_STATUS, 0);
        assert_eq!(inputs.telemetry().right.status, None);
    }
    send(&mut inputs, BATTERY_STATUS, 0);
    let t = inputs.telemetry();
    assert!(t.right.connected);
    assert_eq!(
        (t.left.level, t.right.level, t.right.status),
        (Some(87), Some(100), Some(0))
    );
    inputs.battery[1].disconnected(100);
    assert_eq!(inputs.telemetry().right.level, None);
}
