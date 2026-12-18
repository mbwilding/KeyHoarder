use super::*;

const PUBLISH: u64 = REQUESTS_PER_COPY + 1;

fn check(io: &Io, turn: &mut dyn FnMut() -> bool, default: u8, active: u8) {
    let mut poll = || settle(turn);
    assert_eq!(
        request(io, &mut poll, "settings.defaultLayer\n"),
        format!("{default} ").as_bytes()
    );
    let layer = request(io, &mut poll, "layer.state\n");
    for i in 0..32 {
        assert_eq!(
            layer[2 * i],
            if i == usize::from(active) { b'1' } else { b'0' }
        );
    }
}

#[test]
fn clearing_the_boot_layer_survives_usb_reset_and_only_changes_layer_on_cold_start() {
    for mode in [0, 128] {
        let mut initial = *Journal::factory().selected();
        initial[0] = mode | 3;
        for ticket in 1..=2 * PUBLISH {
            for applied in [false, true] {
                let mut journal = Journal::new(initial).unwrap();
                live(&mut journal, |io, clock, turn| {
                    clock.manual.set(true);
                    clock.markers.set(true);
                    clock.hold.set(Some(ticket));
                    check(io, turn, 3, 3);
                    io.limit_in(0x82, 0);
                    io.send(1, b"settings.defaultLayer 255\nsettings.defaultLayer 1\n");
                    settle(turn);
                    io.event(Event::Reset);
                    settle(turn);
                    io.limit_in(0x82, 16);
                    address_and_configure(io, &mut || settle(turn));
                    check(io, turn, 126, 3);
                    clock.now.set(1001);
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    if applied {
                        clock.apply.set(Some(0..clock.units.get()));
                        settle(turn);
                    }
                    assert!(clock.fault.get().is_none());
                });
                let published = ticket - 1 + u64::from(applied) >= PUBLISH;
                let mut expected = initial;
                expected[0] = mode | if published { 126 } else { 3 };
                assert!(journal.selected() == &expected);
                live(&mut journal, |io, _, turn| {
                    if published {
                        check(io, turn, 126, 0);
                    } else {
                        check(io, turn, 3, 3);
                    }
                });
                assert!(!journal.recovering());
                assert!(journal.selected() == &expected);
            }
        }
    }
}
