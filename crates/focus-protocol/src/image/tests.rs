use super::*;
use crate::{
    END,
    keyboard::{Keyboard, Output},
};

pub(super) fn send<'a>(focus: &'a mut Focus, command: &str) -> &'a [u8] {
    for byte in command.bytes() {
        assert!(focus.push(byte).is_none());
    }
    focus.push(b'\n').unwrap()
}

#[test]
fn sealing_an_erased_or_legacy_header_only_changes_the_header() {
    for (initial, expected) in [(0xff, 0), (0x83, 0x83), (0x7e, 0x7e)] {
        let mut image = [0xff; SIZE];
        image[0] = initial;
        image[4] = 17;
        let before = image;
        seal(&mut image).unwrap();
        assert_eq!(image[..4], [expected, 1, 0xfa, 0x1c]);
        assert_eq!(image[4..], before[4..]);
        let sealed = image;
        seal(&mut image).unwrap();
        assert_eq!(image, sealed);
    }
}

#[test]
fn keymap_prefixes_preserve_flags_and_remaining_layers_across_cold_starts() {
    extern crate std;
    use core::fmt::Write;
    use std::string::String;

    let mut data = [0xff; SIZE];
    save(&mut Focus::default(), &mut data).unwrap();
    data[KEYMAP..PALETTE].fill(0xff);
    let mut expected = data;
    let mut focus = restore(&data).unwrap();
    let mut command = String::from("keymap.custom");
    let mut reply = String::new();
    let codes = [0u16, 65535, 0x0104, 5, 0xe5, 0x48e9, 0x1b, 0x0404];
    for index in 0..800 {
        let key = codes[index % codes.len()];
        write!(command, " {key}").unwrap();
        assert_eq!(send(&mut focus, &command), END);
        let offset = KEYMAP + index * 2;
        expected[offset..offset + 2].copy_from_slice(&key.to_be_bytes());
        save(&mut focus, &mut data).unwrap();
        assert!(data == expected, "position {index}");
        focus = restore(&data).unwrap();
        reply.clear();
        for key in expected[KEYMAP..PALETTE].as_chunks::<2>().0 {
            write!(reply, "{} ", u16::from_be_bytes(*key)).unwrap();
        }
        reply.push_str("\r\n.\r\n");
        assert!(
            send(&mut focus, "keymap.custom") == reply.as_bytes(),
            "position {index}"
        );
    }
}

#[test]
fn macro_prefixes_preserve_saved_suffixes_across_the_stock_replay_cases() {
    extern crate std;
    use core::fmt::Write;
    use std::string::String;

    let mut data = [0xff; SIZE];
    save(&mut Focus::default(), &mut data).unwrap();
    let mut expected = data;
    for (i, byte) in data[MACROS + 2..COMBOS].iter_mut().enumerate() {
        *byte = (i + 2) as u8;
    }
    expected[MACROS..COMBOS].copy_from_slice(&data[MACROS..COMBOS]);
    let mut focus = restore(&data).unwrap();
    let mut command = String::new();
    let mut reply = String::new();
    let mut compare = |bytes: &[u8]| {
        command.clear();
        command.push_str("macros.map");
        for byte in bytes {
            write!(command, " {byte}").unwrap();
        }
        assert_eq!(send(&mut focus, &command), END);
        expected[MACROS..MACROS + bytes.len()].copy_from_slice(bytes);
        save(&mut focus, &mut data).unwrap();
        assert!(data == expected);
        focus = restore(&data).unwrap();
        reply.clear();
        for byte in &expected[MACROS..COMBOS] {
            write!(reply, "{byte} ").unwrap();
        }
        reply.push_str("\r\n.\r\n");
        assert!(send(&mut focus, "macros.map") == reply.as_bytes());
    };
    let mut input = [0; 2048];
    for len in 2..=input.len() {
        if len > 2 {
            input[len - 3] = 11;
        }
        compare(&input[..len]);
    }
    for key in 0..=255 {
        compare(&[8, key, 0, 0]);
    }
}

#[test]
fn macro_chunks_preserve_every_byte_at_each_word_alignment() {
    let mut focus = Focus::default();
    for (index, byte) in focus.model.settings.macros.iter_mut().enumerate() {
        *byte = (index ^ (index >> 8)) as u8;
    }
    let mut baseline = [0xff; SIZE];
    save(&mut focus, &mut baseline).unwrap();
    assert_eq!(&baseline[MACROS..COMBOS], &focus.model.settings.macros);
    for offset in 0..4 {
        let mut bytes = [0xff; SIZE + 3];
        save(&mut focus, &mut bytes[offset..offset + SIZE]).unwrap();
        assert!(bytes[..offset].iter().all(|&b| b == 0xff));
        assert!(bytes[offset..offset + SIZE] == baseline);
        assert!(bytes[offset + SIZE..].iter().all(|&b| b == 0xff));
        let restored = restore(&bytes[offset..offset + SIZE]).unwrap();
        assert_eq!(restored.model.settings.macros, focus.model.settings.macros);
    }
}

#[test]
fn bad_headers_cannot_be_read_or_overwritten() {
    let mut f = Focus::default();
    let mut short = [0xff; SIZE - 1];
    assert_eq!(save(&mut f, &mut short), Err(Error::Length));
    assert!(matches!(restore(&short), Err(Error::Length)));
    assert!(matches!(restore(&[0; SIZE + 1]), Err(Error::Length)));
    for (header, error) in [
        ([0, 0, 255, 255], Error::Version(0)),
        ([0, 2, 255, 255], Error::Version(2)),
        ([0, 1, 1, 2], Error::Layout(513)),
        ([0x8a, 1, 250, 28], Error::Layer(10)),
        ([12, 1, 250, 28], Error::Layer(12)),
    ] {
        let mut data = [0xa5; SIZE];
        data[..4].copy_from_slice(&header);
        let before = data;
        assert_eq!(restore(&data).err(), Some(error));
        assert_eq!(save(&mut f, &mut data), Err(error));
        assert_eq!(data, before);
    }
    assert_eq!(send(&mut f, "settings.crc"), b"7418/0\r\n.\r\n");
}

#[test]
fn exact_stock_bytes_and_readback_survive_two_cold_starts() {
    let mut data = [0xa5; SIZE];
    data[..4].fill(0xff);
    let mut f = Focus::default();
    for command in [
        "keymap.onlyCustom 1",
        "settings.defaultLayer 3",
        "keymap.custom 260 65535 4",
        "superkeys.map 260 224 1 1 1 1",
        "macros.map 3 4 0",
        "palette 1 2 3 4",
        "colormap.map 10 3 0 15",
        "mouse.speedDelay 52 18",
        "qukeys.holdTimeout 4660",
        "superkeys.timeout 1000",
        "idleleds.time_limit 90",
        "idleleds.true_sleep 1",
        "led.brightnessUG.wireless 71",
        "hardware.keyscanInterval 21",
        "capsword.continuation 4",
        "autoshift.timeout 201",
        "combos.window 42",
        "combos.idleTime 123",
    ] {
        assert_eq!(send(&mut f, command), END);
    }
    save(&mut f, &mut data).unwrap();
    assert_eq!(data[..4], [0x83, 1, 250, 28]);
    assert_eq!(data[84..88], [4, 1, 224, 0]);
    assert_eq!(data[1901..1907], [1, 4, 255, 255, 0, 4]);
    assert_eq!(data[3501..3505], [254, 253, 252, 251]);
    assert_eq!(data[3565..3567], [0xa3, 0x0f]);
    assert_eq!(data[4474..4477], [3, 4, 0]);
    assert_eq!(data[1650..1652], [52, 18]);
    assert_eq!(data[4455..4457], [52, 18]);
    assert_eq!(data[4472..4474], [232, 3]);
    assert_eq!(data[1641..1645], 90000u32.to_le_bytes());
    assert_eq!(data[1895..1901], [21, 255, 255, 125, 71, 0]);
    assert_eq!(data[6522..6528], [42, 0, 0, 2, 123, 0]);
    assert_eq!(data[6848..6851], [201, 0, 1]);
    assert_eq!(data[6855], 4);
    for range in [
        4..84,
        1634..1637,
        1661..1895,
        4460..4466,
        6851..6852,
        6856..8192,
    ] {
        assert!(data[range].iter().all(|&byte| byte == 0xa5));
    }
    let original = data;
    for _ in 0..2 {
        let mut boot = restore(&data).unwrap();
        for command in [
            "keymap.custom",
            "superkeys.map",
            "macros.map",
            "palette",
            "colormap.map",
            "combos.map",
            "settings.crc",
            "settings.defaultLayer",
            "keymap.onlyCustom",
            "hardware.keyscanInterval",
        ] {
            assert_eq!(send(&mut boot, command), send(&mut f, command), "{command}");
        }
        for (name, _, _) in FIELDS {
            assert_eq!(send(&mut boot, name), send(&mut f, name), "{name}");
        }
        let mut keyboard = Keyboard::default();
        boot.apply_keyboard(&mut keyboard);
        assert_eq!(keyboard.top_layer(), 3);
        save(&mut boot, &mut data).unwrap();
        assert_eq!(data, original);
    }
}

#[test]
fn restore_rebuilds_aliases_and_replays_the_active_keymap() {
    let mut image = [0xff; SIZE];
    let mut f = Focus::default();
    send(&mut f, "keymap.onlyCustom 1");
    send(&mut f, "keymap.custom 4 53980");
    send(&mut f, "superkeys.map 4 224 1 1 1 1");
    save(&mut f, &mut image).unwrap();
    assert_eq!(image[1901..1905], [0, 4, 0xc0, 0x15]);
    let mut boot = restore(&image).unwrap();
    assert!(send(&mut boot, "keymap.custom").starts_with(b"4 53980 "));
    let mut keyboard = Keyboard::default();
    boot.apply_keyboard(&mut keyboard);
    let mut reports = 0;
    for pressed in [true, false] {
        keyboard.scan_rows(
            [u16::from(pressed), 0, 0, 0, 0],
            || {},
            |out| {
                if let Output::Keyboard(keys) = out {
                    assert_eq!(keys[2], if pressed { 16 } else { 0 });
                    reports += 1;
                }
            },
        );
    }
    assert_eq!(reports, 2);
    send(&mut boot, "superkeys.map 5 225 1 1 1 1");
    save(&mut boot, &mut image).unwrap();
    assert_eq!(image[1903..1905], [0xc1, 0x16]);
}

#[test]
fn invalid_payload_fails_without_repairing_the_source() {
    let mut data = [0xff; SIZE];
    save(&mut Focus::default(), &mut data).unwrap();
    for (index, value, name) in [
        (1633, 2, "idleleds.true_sleep"),
        (1641, 1, "idleleds.time_limit"),
        (6525, 9, "combos.version"),
        (6524, 33, "combos.map"),
        (6528, 80, "combos.map"),
        (6855, 8, "capsword.continuation"),
    ] {
        let mut bad = data;
        bad[index] = value;
        assert_eq!(restore(&bad).err(), Some(Error::Field(name)));
        assert_eq!(bad[index], value);
    }
    data[2..4].fill(0xff);
    assert_eq!(restore(&data).err(), Some(Error::Unsealed));
    seal(&mut data).unwrap();
    data[COMBOS..].fill(0xff);
    assert_eq!(restore(&data).err(), Some(Error::MissingExtensions));
    let mut boot = restore_legacy(&data).unwrap();
    assert_eq!(send(&mut boot, "combos.window"), b"10 \r\n.\r\n");
}

#[test]
fn incomplete_focus_commands_and_transient_actions_do_not_survive_reset() {
    let mut f = Focus::default();
    let mut data = [0xff; SIZE];
    send(&mut f, "led.brightness 42");
    send(&mut f, "layer.moveTo 3");
    send(&mut f, "macros.trigger 1");
    for byte in b"led.brightness 90" {
        f.push(*byte);
    }
    save(&mut f, &mut data).unwrap();
    let mut boot = restore(&data).unwrap();
    assert!(boot.trigger.is_none());
    assert_eq!(boot.active, 1);
    assert_eq!(send(&mut boot, "led.brightness"), b"42 \r\n.\r\n");
    assert_eq!(send(&mut boot, "settings.crc"), b"7418/7418\r\n.\r\n");
    assert_eq!(send(&mut boot, "eeprom.contents"), END);
}

#[test]
fn layout_crc_does_not_authenticate_payload_or_set_boot_validity() {
    let mut image = [0xff; SIZE];
    let mut f = Focus::default();
    f.model.settings.combos[..10].copy_from_slice(&[1, 4, 5, 255, 255, 255, 255, 0, 1, 0x1234]);
    send(&mut f, "hardware.keyscanInterval 21");
    save(&mut f, &mut image).unwrap();
    assert_eq!(send(&mut f, "settings.valid?"), b"true \r\n.\r\n");
    assert_eq!(
        image[6528..6538],
        [4, 5, 255, 255, 255, 255, 0, 1, 0x34, 0x12]
    );
    image[0] = NO_LAYER;
    image[BRIGHTNESS] = 23;
    let mut boot = restore(&image).unwrap();
    assert_eq!(send(&mut boot, "settings.valid?"), b"false \r\n.\r\n");
    assert_eq!(send(&mut boot, "settings.defaultLayer"), b"126 \r\n.\r\n");
    assert_eq!(boot.active, 1);
    assert_eq!(send(&mut boot, "hardware.keyscanInterval"), b"21 \r\n.\r\n");
    assert_eq!(boot.take_keyscan_interval(), None);
    send(&mut boot, "hardware.keyscanInterval 21");
    assert_eq!(boot.take_keyscan_interval(), Some(21));
    assert_eq!(send(&mut boot, "led.brightness"), b"23 \r\n.\r\n");
    assert_eq!(boot.model.settings.combos, f.model.settings.combos);
}

#[test]
fn interrupted_two_page_replacement_can_look_like_a_legacy_image() {
    let mut f = Focus::default();
    send(&mut f, "combos.window 42");
    f.model.settings.macros[2047] = 7;
    let mut complete = [0xff; SIZE];
    save(&mut f, &mut complete).unwrap();

    let mut flash = complete;
    for page in flash.as_chunks_mut::<4096>().0 {
        page.fill(0xff);
    }
    assert!(restore(&flash).is_err());
    let mut partial = (4472..=6520).step_by(4);
    for written in (4..=SIZE).step_by(4) {
        flash[written - 4..written].copy_from_slice(&complete[written - 4..written]);
        assert_eq!(restore(&flash).is_ok(), written >= 6856, "{written}");
        match restore_legacy(&flash) {
            Ok(mut boot) if written < 6856 => {
                assert_eq!(partial.next(), Some(written));
                assert_eq!(boot.model.settings.macros[2047], 255);
                assert_eq!(send(&mut boot, "combos.window"), b"10 \r\n.\r\n");
            }
            Ok(mut boot) => {
                assert_eq!(boot.model.settings.macros[2047], 7);
                assert_eq!(send(&mut boot, "combos.window"), b"42 \r\n.\r\n");
            }
            Err(_) => assert!(written < 6856),
        }
    }
    assert_eq!(partial.next(), None);
}

mod deferred {
    use super::*;
    use eeprom::{Eeprom, Operation::*, Outcome::*};

    fn initial() -> Eeprom {
        let mut data = [0xff; SIZE];
        save(&mut Focus::default(), &mut data).unwrap();
        Eeprom::begin(data)
    }

    fn brightness(store: &mut Eeprom, value: u8) {
        let mut next = *store.buffer();
        next[BRIGHTNESS] = value;
        store.put(&next);
    }

    fn complete(store: &mut Eeprom) {
        assert_eq!(store.finish(Completed), Write);
        assert_eq!(store.finish(Completed), Idle);
        assert!(!store.pending());
        assert_eq!(store.pages(), store.buffer());
    }

    #[test]
    fn partial_map_and_transient_commands_leave_the_previous_deadline_intact() {
        let mut store = initial();
        let mut f = restore(store.pages()).unwrap();
        store.poll(0);
        send(&mut f, "led.brightness 17");
        assert!(store.capture(&mut f, 10).unwrap());
        let before = *store.buffer();
        for command in [
            "settings.valid?",
            "keymap.custom",
            "keymap.custom 4 bad",
            "palette 1 2",
            "led.brightness 65536",
            "led.mode 1",
            "layer.moveTo 1",
            "wireless.rf.channelHop 1",
            "macros.trigger 0",
            "eeprom.contents 1",
        ] {
            send(&mut f, command);
            assert!(!store.capture(&mut f, 900).unwrap(), "{command}");
        }
        for &byte in b"keymap.custom 4 5 6 " {
            assert!(f.push(byte).is_none());
        }
        assert!(!store.capture(&mut f, 1000).unwrap());
        assert_eq!(store.poll(1011), Erase);
        complete(&mut store);
        assert_eq!(store.pages(), &before);
        f.reset_line();
        assert_eq!(send(&mut f, "settings.valid?"), b"false \r\n.\r\n");
        send(&mut f, "settings.defaultLayer 2");
        assert!(store.capture(&mut f, 1012).unwrap());
        assert_eq!(send(&mut f, "settings.valid?"), b"true \r\n.\r\n");
        assert_eq!(store.flush(), Erase);
        complete(&mut store);
        let boot = restore(store.pages()).unwrap();
        assert_eq!(boot.layer, 2);
        assert_eq!(boot.model.custom, Focus::default().model.custom);
    }

    #[test]
    fn stock_guards_and_repeated_edits_survive_a_pause_between_setters() {
        let mut store = initial();
        let mut f = restore(store.pages()).unwrap();
        store.poll(0);
        send(&mut f, "superkeys.waitfor 2000");
        assert!(store.capture(&mut f, 1).unwrap());
        send(&mut f, "superkeys.waitfor 100");
        assert!(!store.capture(&mut f, 800).unwrap());
        send(&mut f, "wireless.rf.power 3");
        assert!(!store.capture(&mut f, 900).unwrap());
        assert_eq!(store.poll(1002), Erase);
        complete(&mut store);
        let mut first = restore(store.pages()).unwrap();
        assert_eq!(send(&mut first, "superkeys.waitfor"), b"2000 \r\n.\r\n");
        assert_eq!(send(&mut first, "wireless.rf.power"), b"0 \r\n.\r\n");
        store.poll(1003);
        for now in [1010, 1910] {
            send(&mut f, "wireless.rf.power 2");
            assert!(store.capture(&mut f, now).unwrap());
        }
        assert_eq!(store.poll(2910), Idle);
        assert_eq!(store.pages()[RF_POWER], 0);
        assert_eq!(store.poll(2911), Erase);
        complete(&mut store);
        assert_eq!(store.pages()[RF_POWER], 2);
    }

    #[test]
    fn edits_restart_the_timer_across_wrap_and_only_the_latest_image_survives() {
        let mut store = initial();
        let start = u32::MAX - 700;
        assert_eq!(store.poll(start), Idle);
        brightness(&mut store, 20);
        store.commit(start);
        brightness(&mut store, 30);
        store.commit(start + 500);
        assert_eq!(store.poll(799), Idle);
        assert_eq!(store.poll(800), Erase);
        assert_ne!(store.pages()[BRIGHTNESS], 30);
        complete(&mut store);
        let mut boot = restore(store.pages()).unwrap();
        assert_eq!(send(&mut boot, "led.brightness"), b"30 \r\n.\r\n");
        assert_eq!(store.poll(801), Idle);
        assert_eq!(store.poll(1802), Idle);
    }

    #[test]
    fn identical_superkeys_only_dirty_a_clean_store_when_an_alias_was_rewritten() {
        let command = "superkeys.map 4 224 1 1 1 1";
        for (keys, bound) in [("keymap.custom 4", false), ("keymap.custom 53980", true)] {
            let mut data = [0xff; SIZE];
            let mut focus = Focus::default();
            send(&mut focus, command);
            send(&mut focus, keys);
            save(&mut focus, &mut data).unwrap();
            for finish_early in [false, true] {
                let mut store = Eeprom::begin(data);
                let mut boot = restore(&data).unwrap();
                send(&mut boot, command);
                if finish_early {
                    while boot.remap_step() {}
                }
                assert!(store.capture(&mut boot, 1).unwrap());
                assert_eq!(store.pages(), store.buffer());
                assert_eq!(store.pending(), bound);
                let mut clean = Eeprom::begin(data);
                send(&mut boot, keys);
                assert!(clean.capture(&mut boot, 2).unwrap());
                assert!(!clean.pending());
            }
        }
    }

    #[test]
    fn clean_commit_is_free_but_stock_keeps_dirty_after_a_successful_update() {
        let mut store = initial();
        let unchanged = *store.pages();
        store.put(&unchanged);
        store.commit(0);
        assert!(!store.pending());
        brightness(&mut store, 10);
        store.commit(1);
        assert_eq!(store.poll(5), Idle);
        assert_eq!(store.poll(1005), Idle);
        assert_eq!(store.poll(1006), Erase);
        complete(&mut store);
        store.commit(1007);
        assert!(store.pending());
        let mut boot = Eeprom::begin(*store.pages());
        boot.commit(1008);
        assert!(!boot.pending());
    }

    #[test]
    fn overlapping_metadata_timers_defer_a_focus_save_through_the_last_expiry() {
        use eeprom::Metadata;
        let mut store = initial();
        let mut focus = restore(store.pages()).unwrap();
        send(&mut focus, "led.brightness 42");
        assert!(store.capture(&mut focus, 0).unwrap());
        let connection = Metadata {
            connection: true,
            name: false,
        };
        let name = Metadata {
            connection: false,
            name: true,
        };
        let none = Metadata::default();
        for (now, triggers, due) in [
            (0, connection, none),
            (500, name, none),
            (1000, connection, none),
            (2000, none, none),
            (2500, none, none),
            (2501, none, name),
            (3000, none, none),
            (3001, none, connection),
            (4001, none, none),
        ] {
            assert_eq!(store.metadata_cycle(now, triggers), due);
            assert_eq!(store.poll(now), Idle);
            assert!(store.pending());
        }
        assert_eq!(store.poll(4002), Erase);
        complete(&mut store);
        assert_eq!(store.pages()[BRIGHTNESS], 42);
    }

    #[test]
    fn immediate_success_restarts_only_an_active_periodic_clock() {
        for active in [false, true] {
            let mut store = initial();
            if active {
                assert_eq!(store.poll(u32::MAX - 10), Idle);
            }
            brightness(&mut store, 18);
            store.commit(u32::MAX - 5);
            assert_eq!(store.flush(), Erase);
            assert_eq!(store.finish(Completed), Write);
            assert_eq!(store.finish_at(Completed, 7), Idle);
            assert_eq!(store.timer_start(), active.then_some(7));
            assert_eq!(store.poll(1007), Idle);
            assert_eq!(store.timer_start(), Some(if active { 7 } else { 1007 }));
            assert_eq!(store.poll(1008), Idle);
            assert_eq!(store.timer_start(), (!active).then_some(1007));
        }
    }

    #[test]
    fn reset_flushes_only_if_pending_and_writes_the_current_buffer() {
        let mut store = initial();
        brightness(&mut store, 18);
        assert_eq!(store.flush(), Idle);
        store.commit(10);
        brightness(&mut store, 19);
        assert_ne!(store.pages()[BRIGHTNESS], 19);
        assert_eq!(store.flush(), Erase);
        complete(&mut store);
        assert_eq!(store.pages()[BRIGHTNESS], 19);
        assert_eq!(store.flush(), Idle);
    }

    #[test]
    fn rejected_write_leaves_erased_pages_until_next_period_or_reset_flush() {
        for reset in [false, true] {
            let mut store = initial();
            brightness(&mut store, 5);
            store.commit(0);
            assert_eq!(store.poll(0), Idle);
            assert_eq!(store.poll(1001), Erase);
            assert_eq!(store.finish(Completed), Write);
            assert_eq!(store.finish(Rejected), Idle);
            assert!(store.pending());
            assert_eq!(store.pages(), &[0xff; SIZE]);
            assert!(restore(store.pages()).is_err());
            assert_eq!(store.poll(1010), Idle);
            assert_eq!(store.poll(2010), Idle);
            if reset {
                assert_eq!(store.flush(), Erase);
            } else {
                assert_eq!(store.poll(2011), Erase);
            }
            complete(&mut store);
            assert_eq!(store.pages()[BRIGHTNESS], 5);
        }
    }

    #[test]
    fn reset_after_write_rejection_discards_the_only_pending_copy() {
        let mut store = initial();
        brightness(&mut store, 72);
        store.commit(0);
        assert_eq!(store.flush(), Erase);
        assert_eq!(store.finish(Completed), Write);
        assert_eq!(store.poll(5000), Write);
        assert_eq!(store.finish(Rejected), Idle);
        assert!(store.pending());
        let mut reboot = Eeprom::begin(*store.pages());
        assert!(!reboot.pending());
        assert_eq!(reboot.flush(), Idle);
        assert_eq!(restore(reboot.buffer()).err(), Some(Error::Version(255)));
    }

    #[test]
    fn rejected_erase_still_submits_a_write_and_can_silently_lose_bits() {
        let mut store = initial();
        brightness(&mut store, 0);
        store.commit(0);
        assert_eq!(store.flush(), Erase);
        complete(&mut store);
        brightness(&mut store, 42);
        store.commit(1);
        assert_eq!(store.flush(), Erase);
        assert_eq!(store.finish(Rejected), Write);
        assert_eq!(store.finish(Completed), Idle);
        assert!(!store.pending());
        assert_eq!(store.pages()[BRIGHTNESS], 0);
        assert_eq!(store.buffer()[BRIGHTNESS], 42);
        assert!(restore(store.pages()).is_ok());
    }

    #[test]
    fn callback_errors_block_both_periodic_and_reset_progress() {
        for write in [false, true] {
            let mut store = initial();
            brightness(&mut store, 70);
            store.commit(0);
            assert_eq!(store.flush(), Erase);
            if write {
                assert_eq!(store.finish(Completed), Write);
            }
            assert_eq!(store.finish(CallbackError), Blocked);
            assert_eq!(store.poll(10000), Blocked);
            assert_eq!(store.flush(), Blocked);
            assert!(store.pending());
        }
    }
}

#[test]
fn timing_setters_accept_byte_pairs_only_for_stock_split_fields() {
    for (name, offset) in [
        ("qukeys.holdTimeout", QUKEYS),
        ("mouse.speedDelay", MOUSE + 1),
        ("mouse.accelDelay", MOUSE + 4),
        ("mouse.wheelDelay", MOUSE + 7),
    ] {
        let mut pages = [0xff; SIZE];
        save(&mut Focus::default(), &mut pages).unwrap();
        let mut focus = restore(&pages).unwrap();
        let mut storage = eeprom::Eeprom::begin(pages);
        for (at, input) in ["1 2", "513", "256 0", "0 256", "1 2 3"].iter().enumerate() {
            for byte in name
                .bytes()
                .chain(core::iter::once(b' '))
                .chain(input.bytes())
            {
                assert!(focus.push(byte).is_none());
            }
            assert_eq!(focus.push(b'\n').unwrap(), END);
            assert_eq!(storage.capture(&mut focus, at as u32), Ok(at < 2));
            assert_eq!(&storage.buffer()[offset..offset + 2], &[1, 2]);
            let mut boot = boot::replay(storage.buffer()).unwrap();
            assert_eq!(send(&mut boot.focus, name), b"513 \r\n.\r\n");
        }
    }
    let mut data = [0xff; SIZE];
    save(&mut Focus::default(), &mut data).unwrap();
    let mut focus = restore(&data).unwrap();
    for line in [
        "superkeys.holdstart 1 2",
        "superkeys.timeout 1 2",
        "superkeys.waitfor 1 2",
        "idleleds.time_limit 1 2",
    ] {
        send(&mut focus, line);
        assert!(!focus.image_commit);
    }
}

#[test]
fn battery_saving_uses_the_low_byte_and_only_boot_repairs_the_erased_value() {
    let mut data = [0xff; SIZE];
    save(&mut Focus::default(), &mut data).unwrap();
    let mut f = restore(&data).unwrap();
    for (line, mode, boot_mode) in [
        ("wireless.battery.savingMode 256", 0, 0),
        ("wireless.battery.savingMode 513", 1, 1),
        ("wireless.battery.savingMode 65534", 254, 254),
        ("wireless.battery.savingMode 65535", 255, 0),
    ] {
        assert_eq!(send(&mut f, line), END);
        assert_eq!(f.saving_mode(), mode);
        save(&mut f, &mut data).unwrap();
        assert_eq!(data[BATTERY], mode);
        let after = boot::replay(&data).unwrap();
        assert_eq!(after.focus.saving_mode(), boot_mode);
        assert_eq!(after.buffer[BATTERY], boot_mode);
    }
}

#[test]
fn legacy_overlap_can_use_all_bits_without_matching_an_erased_timing_word() {
    let mut data = *journal::Journal::factory().selected();
    data[COMBOS..].fill(255);
    data[ROLES + 11] = 255;
    let mut focus = restore_legacy(&data).unwrap();
    assert_eq!(send(&mut focus, "superkeys.overlap"), b"255 \r\n.\r\n");
    data[ROLES + 8..ROLES + 12].fill(255);
    assert_eq!(
        restore_legacy(&data).err(),
        Some(Error::Field("superkeys.holdstart"))
    );
}

#[test]
fn combo_upload_clamps_and_fills_missing_fields_but_restore_rejects_invalid_storage() {
    let mut f = Focus::default();
    let mut data = [0xff; SIZE];
    for command in [
        "combos.window 0",
        "combos.idleTime 65535",
        "combos.map 255 79 80 255 256 257 4 259 511 54115 2 3",
    ] {
        assert_eq!(send(&mut f, command), END);
    }
    save(&mut f, &mut data).unwrap();
    let mut boot = restore(&data).unwrap();
    assert_eq!(send(&mut boot, "combos.window"), b"5 \r\n.\r\n");
    assert_eq!(send(&mut boot, "combos.idleTime"), b"1000 \r\n.\r\n");
    let map = send(&mut boot, "combos.map");
    assert!(map.starts_with(b"32 79 255 255 0 1 4 3 254 54115 2 3 255 255 255 255 0 0 0 "));
    for (offset, byte, name) in [
        (0, 4, "combos.window"),
        (5, 4, "combos.idleTime"),
        (2, 33, "combos.map"),
        (6, 80, "combos.map"),
    ] {
        let mut invalid = data;
        invalid[COMBOS + offset] = byte;
        assert!(matches!(restore(&invalid),Err(Error::Field(field)) if field==name));
    }
    data[COMBOS + 13] = 255;
    let mut original = restore(&data).unwrap();
    assert!(send(&mut original, "combos.map").starts_with(b"32 79 255 255 0 1 4 3 255 54115 "));
}

#[test]
fn live_shift_edits_use_low_bytes_and_clamps_while_startup_restores_defaults() {
    let mut f = Focus::default();
    let mut pages = [0xff; SIZE];
    for command in [
        "autoshift.enabled 256",
        "autoshift.timeout 0",
        "capsword.enabled 258",
        "capsword.continuation 10",
        "capsword.timeout 65535",
    ] {
        assert_eq!(send(&mut f, command), END);
    }
    save(&mut f, &mut pages).unwrap();
    assert_eq!(pages[AUTO_SHIFT..AUTO_SHIFT + 3], [50, 0, 0]);
    assert_eq!(pages[CAPS_WORD..CAPS_WORD + 4], [48, 117, 1, 2]);
    let mut cold = restore(&pages).unwrap();
    assert_eq!(send(&mut cold, "capsword.continuation"), b"2 \r\n.\r\n");
    pages[AUTO_SHIFT..AUTO_SHIFT + 3].copy_from_slice(&[0, 0, 2]);
    pages[CAPS_WORD..CAPS_WORD + 4].copy_from_slice(&[255, 255, 2, 10]);
    assert!(restore(&pages).is_err());
    let repaired = boot::replay(&pages).unwrap();
    assert_eq!(repaired.buffer[AUTO_SHIFT..AUTO_SHIFT + 3], [175, 0, 1]);
    assert_eq!(repaired.buffer[CAPS_WORD..CAPS_WORD + 4], [136, 19, 1, 7]);
}

#[test]
fn sleep_activation_uses_a_byte_and_preserves_padding_across_cold_starts() {
    let mut pages = [0xff; SIZE];
    let mut f = Focus::default();
    pages[IDLE + 1..IDLE + 4].copy_from_slice(&[12, 34, 56]);
    for (line, expected) in [
        ("idleleds.true_sleep 2", 1),
        ("idleleds.true_sleep 256", 0),
        ("idleleds.true_sleep 65535", 1),
    ] {
        assert_eq!(send(&mut f, line), END);
        save(&mut f, &mut pages).unwrap();
        assert_eq!(pages[IDLE..IDLE + 4], [expected, 12, 34, 56]);
        f = restore(&pages).unwrap();
        assert_eq!(send(&mut f, "idleleds.true_sleep")[0], b'0' + expected);
    }
}

#[test]
fn clearing_the_default_keeps_the_live_layer_and_boots_on_layer_zero() {
    let mut f = Focus::default();
    let mut pages = [0xff; SIZE];
    for command in [
        "settings.defaultLayer 259",
        "settings.defaultLayer 12",
        "settings.defaultLayer 125",
    ] {
        assert_eq!(send(&mut f, command), END);
        assert_eq!(f.active, 1 << 3);
        assert_eq!(f.model.default_layer, 3);
    }
    for command in [
        "settings.defaultLayer 255",
        "keymap.onlyCustom 1",
        "settings.defaultLayer 127",
    ] {
        assert_eq!(send(&mut f, command), END);
        assert_eq!(f.active, 1 << 3);
        assert_eq!(f.model.default_layer, 126);
    }
    save(&mut f, &mut pages).unwrap();
    assert_eq!(pages[0], 0xfe);
    let mut boot = restore(&pages).unwrap();
    assert_eq!(boot.active, 1);
    assert_eq!(send(&mut boot, "settings.defaultLayer"), b"126 \r\n.\r\n");
    pages[0] = 0xff;
    let mut unset = restore(&pages).unwrap();
    assert_eq!(send(&mut unset, "keymap.onlyCustom 0"), END);
    save(&mut unset, &mut pages).unwrap();
    assert_eq!(pages[0], 126);
}

#[test]
fn custom_only_switch_does_not_publish_an_unbootable_layer_index() {
    let mut f = Focus::default();
    let mut pages = [0xff; SIZE];
    for command in ["settings.defaultLayer 10", "settings.defaultLayer 11"] {
        send(&mut f, "keymap.onlyCustom 0");
        send(&mut f, command);
        send(&mut f, "keymap.onlyCustom 1");
        save(&mut f, &mut pages).unwrap();
        assert_eq!(pages[0], 0x80);
        assert_eq!(restore(&pages).unwrap().active, 1);
    }
}
