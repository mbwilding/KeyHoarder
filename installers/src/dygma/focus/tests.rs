use super::*;
use crate::dygma::backup::tests::fixture;
use config_client::model::record;
use std::{cell::Cell, collections::BTreeMap, sync::LazyLock};

fn wired_target() -> Target {
    crate::targets()
        .find(|t| crate::dygma::uf2::compatible(*t))
        .unwrap()
}

fn target() -> Target {
    crate::targets()
        .find(|t| t.keyboard.model == "defy")
        .unwrap()
}

static SETTINGS: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    fixture()["backup"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["command"].as_str().unwrap().to_owned(),
                entry["data"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
});

fn scanner() -> Vec<u8> {
    scanner_image(false)
}

fn scanner_image(wired: bool) -> Vec<u8> {
    let mut bytes = vec![0; 15872];
    bytes[4352..4356].copy_from_slice(&0x20042000u32.to_le_bytes());
    bytes[4356..4360].copy_from_slice(&0x10006109u32.to_le_bytes());
    if wired {
        let marker = dygma_half_loader::WIRED_SCANNER;
        bytes[4500..4500 + marker.len()].copy_from_slice(marker);
    }
    let crc = crc32(&bytes[4096..]);
    for (i, word) in [1, 28, 0, 0x6000, 11776, crc, 65536].iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    let seal = crc32(&bytes[..28]);
    bytes[8..12].copy_from_slice(&seal.to_le_bytes());
    bytes
}

#[derive(Default)]
struct Mock {
    fail_at: Option<usize>,
    calls: Vec<String>,
    writes: [Vec<u8>; 2],
    side: usize,
    step: Option<Step>,
    time: Cell<u32>,
    late: bool,
    legacy: bool,
    wired: bool,
    changed: bool,
    replies: BTreeMap<&'static str, std::collections::VecDeque<String>>,
    checkpoint: Option<Vec<u8>>,
    storage_failed: bool,
}

impl Bridge for Mock {
    async fn request(&mut self, packet: &[u8], _: u8) -> Result<String, String> {
        let name = if packet.starts_with(WRITE) {
            "write"
        } else {
            std::str::from_utf8(packet)
                .unwrap()
                .strip_suffix('\n')
                .unwrap()
        };
        self.calls.push(name.into());
        if Some(self.calls.len()) == self.fail_at {
            return Ok("bad".into());
        }
        if let Some(reply) = self
            .replies
            .get_mut(name)
            .and_then(|replies| replies.pop_front())
        {
            return Ok(reply);
        }
        let result = match name {
            "hardware.version" if self.wired => "Dygma Wired",
            "hardware.chip_id" if self.wired => "E661640843123423",
            "hardware.version" if self.legacy => "Other-wireless",
            "hardware.version" => "Defy-wireless",
            "help" if self.legacy || self.wired => return Ok(REQUIRED.join("\n")),
            "hardware.chip_id" => "   1aBcd12345678",
            "help" => {
                return Ok(format!(
                    "{}\nupgrade.keyscanner.getWriteSize",
                    REQUIRED.join("\r\n")
                ));
            }
            "upgrade.keyscanner.getWriteSize" => "2048 true",
            "upgrade.start" => {
                assert_eq!(self.checkpoint.is_some(), !self.wired);
                ""
            }
            "upgrade.isReady" if self.time.get() == 0 => "false",
            "upgrade.isReady" => "true",
            "upgrade.keyscanner.isConnected 0" | "upgrade.keyscanner.isConnected 1" => "true",
            "upgrade.keyscanner.isBootloader 0" | "upgrade.keyscanner.isBootloader 1" => "false",
            "upgrade.keyscanner.begin 0" => {
                self.side = 0;
                "true"
            }
            "upgrade.keyscanner.begin 1" => {
                self.side = 1;
                "true"
            }
            "upgrade.keyscanner.getInfo" => {
                let image = &self.writes[self.side];
                let (version, crc) = if image.is_empty() {
                    let changed = self.changed
                        && self
                            .calls
                            .iter()
                            .filter(|name| name.starts_with("upgrade.keyscanner.begin"))
                            .count()
                            >= 3;
                    (123456 + self.side as u32, if changed { 2345 } else { 1234 })
                } else {
                    assert_eq!(image, &scanner_image(self.wired));
                    (65536, crc32(&image[4096..]))
                };
                return Ok(format!("1 20480 {version} {crc} true"));
            }
            "upgrade.keyscanner.validate" | "upgrade.keyscanner.finish" => "true",
            "write" => {
                let p = &packet[WRITE.len()..];
                assert_eq!(p.len(), 268);
                let current = &mut self.writes[self.side];
                assert_eq!(&p[0..4], &(START + current.len() as u32).to_le_bytes());
                assert_eq!(&p[4..8], &256u32.to_le_bytes());
                assert_eq!(&p[264..], &crc32(&p[8..264]).to_le_bytes());
                current.extend(&p[8..264]);
                "true"
            }
            _ => SETTINGS
                .get(name)
                .unwrap_or_else(|| panic!("Unexpected command {name}")),
        };
        Ok(result.into())
    }
    async fn restart(&mut self) -> Option<String> {
        assert_eq!(self.step, Some(Step::Restart));
        assert_eq!(self.calls.last().unwrap(), "upgrade.keyscanner.finish");
        self.calls.push("upgrade.neuron".into());
        (self.fail_at == Some(self.calls.len())).then(|| "Restart not confirmed".into())
    }
    fn milliseconds(&self) -> f64 {
        self.time.get().into()
    }
    async fn pause(&self) {
        self.time.set(if self.late { 30_000 } else { 300 });
    }
    fn remember(&mut self, chip: [u32; 2], backup: &Backup) -> Result<(), String> {
        assert_eq!(chip, [0x12345678, 0x1abcd]);
        if self.storage_failed {
            return Err("Cannot store settings".into());
        }
        self.checkpoint = Some(record(&backup.model).unwrap());
        Ok(())
    }
    fn progress(&mut self, step: Step) {
        self.step = Some(step);
    }
}

#[test]
fn wired_restarts_only_after_a_fresh_press_and_two_verified_scanners() {
    let image = scanner_image(true);
    let run = |link: &mut Mock| embassy_futures::block_on(wired(wired_target(), link, &image));
    let mut success = Mock {
        wired: true,
        ..Default::default()
    };
    assert_eq!(run(&mut success).unwrap(), None);
    assert_eq!(success.writes, [image.clone(), image.clone()]);
    assert!(success.checkpoint.is_none());
    assert_eq!(success.step, Some(Step::Restart));
    assert_eq!(success.calls.last().unwrap(), "upgrade.neuron");
    assert!(
        !success
            .calls
            .iter()
            .any(|name| name == "upgrade.keyscanner.getWriteSize")
    );
    let mut unconfirmed = Mock {
        wired: true,
        fail_at: Some(success.calls.len()),
        ..Default::default()
    };
    assert!(run(&mut unconfirmed).unwrap().is_some());
    let first = success
        .calls
        .iter()
        .position(|name| name == "write")
        .unwrap();
    for i in 1..success.calls.len() {
        let mut failed = Mock {
            wired: true,
            fail_at: Some(i),
            ..Default::default()
        };
        assert!(run(&mut failed).is_err());
        assert_eq!(failed.calls.len(), i);
        assert_ne!(failed.step, Some(Step::Restart));
        if i <= first {
            assert!(failed.writes.iter().all(Vec::is_empty));
        }
    }
}

#[test]
fn matching_wired_half_is_validated_but_never_rewritten() {
    let image = scanner_image(true);
    for side in [0, 1] {
        let mut link = Mock {
            wired: true,
            ..Default::default()
        };
        link.writes[side] = image.clone();
        assert_eq!(
            embassy_futures::block_on(wired(wired_target(), &mut link, &image)).unwrap(),
            None
        );
        assert_eq!(link.writes, [image.clone(), image.clone()]);
        assert_eq!(
            link.calls.iter().filter(|c| *c == "write").count(),
            image.len() / BLOCK
        );
        assert_eq!(link.calls.last().unwrap(), "upgrade.neuron");
    }
}

#[test]
fn wired_refuses_wrong_hardware_stale_confirmation_and_invalid_scanners() {
    let mut bad = Mock {
        wired: true,
        ..Default::default()
    };
    assert!(embassy_futures::block_on(wired(wired_target(), &mut bad, &[0; 256])).is_err());
    assert!(embassy_futures::block_on(wired(wired_target(), &mut bad, &scanner())).is_err());
    assert!(bad.calls.is_empty());
    for (name, reply) in [
        ("hardware.version", "Defy-wireless"),
        ("hardware.chip_id", "0000000000000000"),
        ("hardware.chip_id", "E661640843123424"),
        ("hardware.chip_id", "   1aBcd12345678"),
        ("upgrade.isReady", "true"),
        ("upgrade.keyscanner.isConnected 1", "false"),
        ("upgrade.keyscanner.isBootloader 0", "true"),
        ("upgrade.keyscanner.getInfo", "2 20480 123 456 true"),
    ] {
        let mut link = Mock {
            wired: true,
            ..Default::default()
        };
        link.replies.insert(name, [reply.into()].into());
        assert!(
            embassy_futures::block_on(wired(wired_target(), &mut link, &scanner_image(true)))
                .is_err()
        );
        assert!(link.writes.iter().all(Vec::is_empty));
    }
}

#[test]
fn every_refusal_stops_before_the_next_command() {
    let image = scanner();
    let run = |link: &mut Mock| embassy_futures::block_on(prepare(link, target(), &image));
    let mut success = Mock::default();
    run(&mut success).unwrap();
    assert_eq!(success.step, Some(Step::Restart));
    assert_eq!(success.writes, [image.clone(), image.clone()]);
    let first = success.calls.iter().position(|c| c == "write").unwrap();
    assert_eq!(
        success.calls[..first]
            .iter()
            .filter(|c| c.starts_with("upgrade.keyscanner.begin"))
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "upgrade.keyscanner.begin 0",
            "upgrade.keyscanner.begin 1",
            "upgrade.keyscanner.begin 0"
        ]
    );
    for i in 1..=success.calls.len() {
        let mut failed = Mock {
            fail_at: Some(i),
            ..Default::default()
        };
        assert!(run(&mut failed).is_err());
        assert_eq!(failed.calls.len(), i);
        assert_ne!(failed.step, Some(Step::Restart));
        if i <= first {
            assert!(failed.writes.iter().all(Vec::is_empty));
        }
    }
    let mut expired = Mock {
        late: true,
        ..Default::default()
    };
    assert!(run(&mut expired).is_err());
    assert!(expired.writes.iter().all(Vec::is_empty));
}

#[test]
fn stock_frames_require_one_bounded_reply() {
    let bytes = b"true \r\n.\r\n";
    for end in 0..bytes.len() {
        assert_eq!(frame(&bytes[..end], false), Ok(None));
    }
    assert_eq!(frame(bytes, false), Ok(Some("true")));
    assert_eq!(frame(END, false), Ok(Some("")));
    assert!(frame(&bytes.repeat(2), true).is_err());
    assert!(frame(&[b'0'; 16385], false).is_err());
    assert!(validate(&[0; 16384]).is_err());
}

#[test]
fn compatible_help_and_seals() {
    let help = format!("{}\r\n.\r\n", dygma_device::defy::FOCUS_HELP);
    let commands = frame(help.as_bytes(), true).unwrap().unwrap();
    assert!(
        REQUIRED
            .iter()
            .all(|c| commands.split_ascii_whitespace().any(|n| n == *c))
    );
    assert!(frame(help.as_bytes(), false).is_err());
    assert!(seal("1 20480 123 456 true").is_some());
    for bad in [
        "2 20480 123 456 true",
        "1 20481 123 456 true",
        "1 20480 123 456 false",
        "1 20480 123 456 true 0",
    ] {
        assert!(seal(bad).is_none());
    }
}

#[test]
fn stock_identity_preserves_word_padding_and_order() {
    assert_eq!(chip_id("12345678       0"), Some([0, 0x12345678]));
    for id in [
        "",
        "ffffffffffffffff",
        "0000000000000000",
        "12345678  2 1234",
        "ffffg12311223344",
        "00000000+1234567",
    ] {
        assert!(chip_id(id).is_none());
    }
}

#[test]
fn same_bridge_accepts_another_manifest_and_stops_if_a_seal_changes() {
    let mut target = crate::targets()
        .find(|t| t.keyboard.model == "defy")
        .unwrap();
    target.profile.hardware = "Other-wireless";
    target.profile.loader_usb = [0x35ef, 0x20];
    assert_eq!(target.loader(), (0x35ef, 0x20));
    let image = scanner();
    for changed in [false, true] {
        let mut link = Mock {
            legacy: true,
            changed,
            ..Default::default()
        };
        let result = embassy_futures::block_on(prepare(&mut link, target, &image));
        assert_eq!(result.is_err(), changed);
        assert_eq!(link.writes.iter().all(Vec::is_empty), changed);
        assert!(link.calls.iter().all(|query| !matches!(
            query.as_str(),
            "version" | "hardware.firmware" | "upgrade.keyscanner.getWriteSize"
        )));
    }
}

#[test]
fn captures_the_live_layout_twice_before_upgrade_without_pairing_data() {
    let expected = Backup::parse(target(), fixture().to_string().as_bytes()).unwrap();
    let mut link = Mock::default();
    embassy_futures::block_on(prepare(&mut link, target(), &scanner())).unwrap();
    assert_eq!(link.checkpoint, Some(record(&expected.model).unwrap()));
    let start = link
        .calls
        .iter()
        .position(|c| c == "upgrade.start")
        .unwrap();
    let reads = &link.calls[..start];
    assert_eq!(SETTINGS.len(), 43);
    for name in SETTINGS.keys() {
        assert_eq!(reads.iter().filter(|c| *c == name).count(), 2);
    }
    assert!(!reads.iter().any(|name| name.contains("syncPairing")));
}

#[test]
fn only_complete_consistent_readings_can_start_an_upgrade() {
    let keys = &SETTINGS["keymap.custom"];
    for (name, responses, message) in [
        ("keymap.custom", vec!["4".into(), "4 4".into()], "2 of 800"),
        (
            "keymap.custom",
            vec![keys.clone(), "5 ".repeat(800)],
            "disagreed",
        ),
        (
            "settings.defaultLayer",
            vec!["2".into(), "3".into()],
            "disagreed",
        ),
        ("keymap.onlyCustom", vec!["0".into()], "custom layouts"),
        ("macros.map", vec!["256 ".repeat(2048)], "incompatible"),
        (
            "hardware.chip_id",
            vec!["   1aBcd12345678".into(), "   1aBcd12345679".into()],
            "Neuron changed",
        ),
    ] {
        let mut link = Mock::default();
        link.replies.insert(name, responses.into());
        let why = embassy_futures::block_on(prepare(&mut link, target(), &scanner())).unwrap_err();
        assert!(why.contains(message), "{why}");
        assert!(!why.to_lowercase().contains("backup"));
        assert!(link.checkpoint.is_none());
        assert!(!link.calls.iter().any(|c| c.starts_with("upgrade.")));
    }
}

#[test]
fn a_short_read_is_retried_but_unavailable_storage_stops_before_activation() {
    let mut link = Mock::default();
    link.replies.insert("keymap.custom", ["4 4".into()].into());
    embassy_futures::block_on(prepare(&mut link, target(), &scanner())).unwrap();
    assert_eq!(
        link.calls.iter().filter(|c| *c == "keymap.custom").count(),
        3
    );

    let mut link = Mock {
        storage_failed: true,
        ..Default::default()
    };
    assert!(embassy_futures::block_on(prepare(&mut link, target(), &scanner())).is_err());
    assert!(link.checkpoint.is_none());
    assert!(!link.calls.iter().any(|c| c.starts_with("upgrade.")));
}
