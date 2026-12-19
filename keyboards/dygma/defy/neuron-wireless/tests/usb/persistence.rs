use super::{address_and_configure, request, session_with};
use embassy_usb::driver::Event;
use focus_protocol::{
    Focus,
    image::{
        self,
        writer::{Completion, Step, Writer},
    },
};

pub(super) fn start() -> (Writer, [u8; image::SIZE]) {
    let mut pages = [0xff; image::SIZE];
    image::save(&mut Focus::default(), &mut pages).unwrap();
    (Writer::open(&pages).unwrap(), pages)
}

pub(super) fn reboot(writer: Writer, pages: [u8; image::SIZE]) -> Focus {
    image::restore(&flush(writer, pages)).unwrap()
}

pub(super) fn flush(mut writer: Writer, mut pages: [u8; image::SIZE]) -> [u8; image::SIZE] {
    writer.request_reset();
    for now in 0..512 {
        let ticket = match writer.poll(now, &pages) {
            Step::Progress => continue,
            Step::Erase { ticket } => {
                pages.fill(0xff);
                ticket
            }
            Step::Program {
                ticket,
                offset,
                bytes,
            } => {
                pages[offset..offset + bytes.len()].copy_from_slice(bytes);
                ticket
            }
            Step::ResetReady => return pages,
            _ => panic!("unexpected settings operation"),
        };
        assert!(writer.complete(now, ticket, Completion::Success));
    }
    panic!("settings flush timed out");
}

#[test]
fn cold_boot_applies_a_cdc_keymap_and_discards_an_unfinished_replacement() {
    let (mut writer, pages) = start();
    let keys = format!("4 {}", "0 ".repeat(799));
    session_with(Some(&mut writer.focus), |io, _, poll| {
        request(io, poll, &format!("keymap.custom {keys}\n"));
        request(io, poll, "keymap.onlyCustom 1\n");
        request(io, poll, "led.brightness 70\n");
        for part in format!("keymap.custom {}", "5 ".repeat(799))
            .as_bytes()
            .chunks(64)
        {
            io.send(1, part);
            poll();
        }
    });
    let mut boot = reboot(writer, pages);
    session_with(Some(&mut boot), |io, events, poll| {
        assert_eq!(request(io, poll, "keymap.custom\n"), keys.as_bytes());
        assert_eq!(request(io, poll, "led.brightness\n"), b"70 ");
        let mut matrix = dygma_split_link::Matrix::default();
        for pressed in [true, false] {
            matrix.update(dygma_protocol::Side::Left, [u8::from(pressed), 0, 0, 0, 0]);
            events.scan(&matrix);
            poll();
            let mut report = [0; 30];
            report[0] = 1;
            report[2] = if pressed { 1 << 4 } else { 0 };
            assert_eq!(io.recv(0x83).unwrap(), report);
        }
    });
}

#[test]
fn accepted_edits_survive_blocked_cdc_ack_and_bus_reset_before_a_cold_start() {
    let (mut writer, pages) = start();
    session_with(Some(&mut writer.focus), |io, _, poll| {
        io.limit_in(0x82, 0);
        io.send(1, b"led.brightness 73\nled.brightness 32\n");
        poll();
        assert_eq!(io.recv(0x82), None);
        io.event(Event::Reset);
        io.limit_in(0x82, 1);
        address_and_configure(io, poll);
        assert_eq!(request(io, poll, "led.brightness\n"), b"73 ");
    });
    let mut boot = reboot(writer, pages);
    session_with(Some(&mut boot), |io, _, poll| {
        assert_eq!(request(io, poll, "led.brightness\n"), b"73 ");
    });
}

#[test]
fn rf_power_uses_the_low_byte_and_only_channel_hop_is_volatile() {
    let (mut writer, pages) = start();
    session_with(Some(&mut writer.focus), |io, _, poll| {
        for command in [
            "wireless.rf.power 258\n",
            "wireless.rf.power 3\n",
            "wireless.rf.channelHop 65535\n",
        ] {
            assert!(request(io, poll, command).is_empty());
        }
        assert_eq!(request(io, poll, "wireless.rf.power\n"), b"2 ");
        assert_eq!(request(io, poll, "wireless.rf.channelHop\n"), b"65535 ");
    });
    let mut boot = reboot(writer, pages);
    session_with(Some(&mut boot), |io, _, poll| {
        assert_eq!(request(io, poll, "wireless.rf.power\n"), b"2 ");
        assert_eq!(request(io, poll, "wireless.rf.channelHop\n"), b"0 ");
    });
}

#[test]
fn superkey_guard_and_live_group_reset_match_after_cdc_save() {
    for persisted in [false, true] {
        let (mut writer, pages) = start();
        session_with(persisted.then_some(&mut writer.focus), |io, _, poll| {
            for line in [
                "superkeys.waitfor 1999\n",
                "superkeys.waitfor 2000\n",
                "superkeys.waitfor 10\n",
                "superkeys.timeout 300\n",
                "superkeys.repeat 256\n",
                "superkeys.overlap 511\n",
                "superkeys.holdstart 65534\n",
            ] {
                assert!(request(io, poll, line).is_empty());
            }
            for (name, expected) in [
                ("waitfor", 2000),
                ("timeout", 300),
                ("repeat", 0),
                ("overlap", 255),
                ("holdstart", 65534),
            ] {
                assert_eq!(
                    request(io, poll, &format!("superkeys.{name}\n")),
                    format!("{expected} ").as_bytes()
                );
            }
            request(io, poll, "superkeys.holdstart 65535\n");
            for (name, expected) in [
                ("waitfor", 500),
                ("timeout", 144),
                ("repeat", 20),
                ("overlap", 80),
                ("holdstart", 236),
            ] {
                assert_eq!(
                    request(io, poll, &format!("superkeys.{name}\n")),
                    format!("{expected} ").as_bytes()
                );
            }
            request(io, poll, "superkeys.waitfor 301\n");
            assert_eq!(request(io, poll, "superkeys.waitfor\n"), b"301 ");
        });
        if persisted {
            let saved = flush(writer, pages);
            assert_eq!(
                &saved[4460..4474],
                &[255, 255, 255, 255, 0, 0, 45, 1, 236, 0, 20, 80, 144, 0]
            );
            let mut cold = image::restore(&saved).unwrap();
            session_with(Some(&mut cold), |io, _, poll| {
                assert_eq!(request(io, poll, "superkeys.waitfor\n"), b"301 ");
                assert_eq!(request(io, poll, "superkeys.holdstart\n"), b"236 ");
            });
        }
    }
}

#[test]
fn qukey_minimum_hold_mirrors_only_on_a_live_write_and_the_last_overlap_survives() {
    for minimum_last in [false, true] {
        let (mut writer, pages) = start();
        let overlap = if minimum_last { 244 } else { 27 };
        session_with(Some(&mut writer.focus), |io, _, poll| {
            request(io, poll, "superkeys.overlap 27\n");
            request(io, poll, "qukeys.minimumHoldTime 500\n");
            assert_eq!(request(io, poll, "superkeys.overlap\n"), b"244 ");
            if !minimum_last {
                request(io, poll, "superkeys.overlap 27\n");
            }
            request(io, poll, "qukeys.minimumHoldTime 1 2\n");
            assert_eq!(request(io, poll, "qukeys.minimumHoldTime\n"), b"244 ");
            assert_eq!(
                request(io, poll, "superkeys.overlap\n"),
                format!("{overlap} ").as_bytes()
            );
        });
        let saved = flush(writer, pages);
        assert_eq!(saved[4458], 244);
        assert_eq!(saved[4471], overlap);
        let mut cold = image::restore(&saved).unwrap();
        session_with(Some(&mut cold), |io, _, poll| {
            assert_eq!(request(io, poll, "qukeys.minimumHoldTime\n"), b"244 ");
            assert_eq!(
                request(io, poll, "superkeys.overlap\n"),
                format!("{overlap} ").as_bytes()
            );
        });
    }
}

#[test]
fn byte_setters_persist_the_low_byte_and_plugin_startup_checks_qukey_overlap() {
    let (mut writer, pages) = start();
    let fields = [
        ("led.fade", 1632),
        ("mouse.speed", 1649),
        ("mouse.accelSpeed", 1652),
        ("mouse.wheelSpeed", 1655),
        ("mouse.speedLimit", 1658),
        ("led.brightness", 1896),
        ("led.brightnessUG", 1897),
        ("led.brightness.wireless", 1898),
        ("led.brightnessUG.wireless", 1899),
        ("qukeys.overlapThreshold", 4457),
        ("qukeys.minimumPriorInterval", 4459),
    ];
    session_with(Some(&mut writer.focus), |io, _, poll| {
        for (name, _) in fields {
            request(io, poll, &format!("{name} 65534\n"));
            assert_eq!(request(io, poll, &format!("{name}\n")), b"254 ");
        }
    });
    let saved = flush(writer, pages);
    for (name, offset) in fields {
        assert_eq!(saved[offset], 254, "{name}");
    }
    let mut journal = image::journal::Journal::new(saved).unwrap();
    let mut runtime = image::journal::Runtime::default();
    let (focus, _) = runtime.open_with_plugin_defaults(&mut journal).unwrap();
    session_with(Some(focus), |io, _, poll| {
        for (name, _) in fields {
            let expected: &[u8] = if name == "qukeys.overlapThreshold" {
                b"80 "
            } else {
                b"254 "
            };
            assert_eq!(request(io, poll, &format!("{name}\n")), expected);
        }
    });
}
