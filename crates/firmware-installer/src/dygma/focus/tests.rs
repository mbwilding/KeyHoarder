use super::*;
use std::cell::Cell;

fn scanner() -> Vec<u8> {
    let mut bytes = vec![0; 15872];
    bytes[4352..4356].copy_from_slice(&0x20042000u32.to_le_bytes());
    bytes[4356..4360].copy_from_slice(&0x10006109u32.to_le_bytes());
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
    changed: bool,
    keymaps: std::collections::VecDeque<&'static str>,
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
        let result = match name {
            "hardware.version" if self.legacy => "Other-wireless",
            "hardware.version" => "Defy-wireless",
            "help" if self.legacy => return Ok(REQUIRED.join("\n")),
            "hardware.chip_id" => "   1aBcd12345678",
            "help" => {
                return Ok(format!(
                    "{}\nupgrade.keyscanner.getWriteSize",
                    REQUIRED.join("\r\n")
                ));
            }
            "upgrade.keyscanner.getWriteSize" => "2048 true",
            "keymap.custom" => self.keymaps.pop_front().unwrap_or("4 4 4"),
            "upgrade.start" => "",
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
                    assert_eq!(image, &scanner());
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
            _ => panic!("Unexpected command {name}"),
        };
        Ok(result.into())
    }
    fn milliseconds(&self) -> f64 {
        self.time.get().into()
    }
    async fn pause(&self) {
        self.time.set(if self.late { 30_000 } else { 300 });
    }
    fn remember(&mut self, chip: [u32; 2], _: &Backup) -> Result<(), String> {
        assert_eq!(chip, [0x12345678, 0x1abcd]);
        Ok(())
    }
    fn progress(&mut self, step: Step) {
        self.step = Some(step);
    }
}

#[test]
fn every_refusal_stops_before_the_next_command() {
    let backup = Backup {
        target: crate::targets()
            .find(|t| t.keyboard.model == "defy")
            .unwrap(),
        model: Default::default(),
        checks: vec![("keymap.custom", vec![4, 4, 4])],
    };
    let image = scanner();
    let run = |link: &mut Mock| embassy_futures::block_on(prepare(link, &backup, &image));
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
    let backup = Backup {
        target,
        model: Default::default(),
        checks: vec![("keymap.custom", vec![4, 4, 4])],
    };
    let image = scanner();
    for changed in [false, true] {
        let mut link = Mock {
            legacy: true,
            changed,
            ..Default::default()
        };
        let result = embassy_futures::block_on(prepare(&mut link, &backup, &image));
        assert_eq!(result.is_err(), changed);
        assert_eq!(link.writes.iter().all(Vec::is_empty), changed);
        assert!(link.calls.iter().all(|query| !matches!(
            query.as_str(),
            "version" | "hardware.firmware" | "upgrade.keyscanner.getWriteSize"
        )));
    }
}

#[test]
fn distinguishes_short_unstable_and_stale_keymaps() {
    let compare = |responses: [&'static str; 2]| {
        let mut link = Mock {
            keymaps: responses.into(),
            ..Default::default()
        };
        let result = embassy_futures::block_on(check_setting(&mut link, "keymap.custom", &[4; 3]));
        assert_eq!(link.calls, ["keymap.custom"; 2]);
        result
    };
    compare(["4 4", "4 4 4 "]).unwrap();
    assert!(compare(["4", "4 4"]).unwrap_err().contains("2 of 3"));
    assert!(
        compare(["4 5 4", "4 4 4"])
            .unwrap_err()
            .contains("disagreed")
    );
    assert!(compare(["4 5 4", "4 5 4"]).unwrap_err().contains("1 of 3"));
}
