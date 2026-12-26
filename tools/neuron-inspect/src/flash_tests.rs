#[path = "entry/tests.rs"]
mod entry_tests;
use super::*;
use std::io;

#[test]
fn confirmation_uses_the_defy_manifest_and_deadline() {
    let prompt = confirmation_prompt();
    assert!(prompt.starts_with(keyboards::DYGMA_DEFY.flash_instructions));
    assert!(prompt.ends_with(&format!("{} seconds.", KEY_WINDOW.as_secs())));
}

#[derive(Default)]
struct Mock {
    sent: Vec<u8>,
    reads: Vec<usize>,
    fault: Option<(usize, &'static [u8])>,
    fragments: std::collections::VecDeque<&'static [u8]>,
    pending_after: Option<usize>,
}

impl io::Write for Mock {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.sent.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl io::Read for Mock {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reads.push(self.sent.len());
        let reply = match self.fault {
            Some((at, reply)) if at == self.reads.len() => reply,
            _ => self.fragments.pop_front().unwrap_or(b"ACK\r\n"),
        };
        if reply.is_empty() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        buf[..reply.len()].copy_from_slice(reply);
        Ok(reply.len())
    }
}

impl Link for Mock {
    fn settle(&self) {}
    fn ensure_idle(&self) -> Result<()> {
        if self.pending_after == Some(self.reads.len()) {
            return Err("unexpected pending bytes".into());
        }
        Ok(())
    }

    fn timeout(&mut self, _: Duration) -> Result<()> {
        Ok(())
    }
}

#[test]
fn partial_last_page_rounds_only_the_erase() -> Result<()> {
    let mut image = [0xab; 4096 + 4];
    image[4096..].copy_from_slice(&[0, 0xff, b'#', b'A']);
    let plan = Plan::new(APP, &image)?;
    let mut link = Mock::default();
    check_start(program(&mut link, &plan), || {
        panic!("unexpected enumeration check")
    })?;

    let mut expected = b"E0002e000,00002000#U00001000#".to_vec();
    expected.extend_from_slice(&image[..4096]);
    expected.extend_from_slice(b"W0002e000,00001000#U00000004#");
    expected.extend_from_slice(&image[4096..]);
    expected.extend_from_slice(b"W0002f000,00000004#C0002e000,00001004,b4f95426#S#");
    assert_eq!(link.sent, expected);
    assert_eq!(link.reads, [19, 29, 4144, 4154, 4177, 4205, 4207]);
    Ok(())
}

#[test]
fn bad_reply_stops_before_any_further_write() -> Result<()> {
    let plan = Plan::new(APP, b"test")?;
    let expected =
        b"E0002e000,00001000#U00000004#testW0002e000,00000004#C0002e000,00000004,d87f7e0c#S#";
    for (index, end) in [19, 29, 52, expected.len() - 2, expected.len()]
        .into_iter()
        .enumerate()
    {
        for reply in [
            b"N".as_slice(),
            b"",
            b"AA",
            b"ACK\n",
            b"ACK\r\nA",
            b"ERR\r\n",
        ] {
            let mut link = Mock {
                fault: Some((index + 1, reply)),
                ..Mock::default()
            };
            let result = program(&mut link, &plan);
            let error = result.as_ref().unwrap_err().to_string();
            assert_eq!(error.contains("CRC32 verification failed"), index == 3);
            let mut observed = false;
            assert!(
                check_start(result, || {
                    observed = true;
                    String::new()
                })
                .is_err()
            );
            assert_eq!(observed, index == 4 && reply.is_empty());
            assert_eq!(
                error.contains("Writes and CRC32 acknowledged. Start unconfirmed"),
                index == 4
            );
            assert_eq!(link.sent, expected[..end]);
            assert_eq!(link.reads.len(), index + 1);
        }
    }
    Ok(())
}

pub(super) fn interrupted_start(len: usize, observe: impl FnOnce() -> String) -> String {
    let plan = Plan::new(APP, b"test").unwrap();
    let ack = &b"ACK\r\n"[..];
    let mut link = Mock::default();
    link.fragments
        .extend([ack, ack, ack, ack, &ack[..len], &[]]);
    let error = check_start(program(&mut link, &plan), observe).unwrap_err();
    assert_eq!(
        link.sent,
        b"E0002e000,00001000#U00000004#testW0002e000,00000004#C0002e000,00000004,d87f7e0c#S#"
    );
    error.to_string()
}

#[test]
fn missing_start_suffix_leaves_boot_unconfirmed_without_retry() {
    for len in 0..5 {
        let error = interrupted_start(len, || "Observed application".into());
        assert!(error.contains("Observed application"));
    }
}

#[test]
fn partial_crc_reply_cannot_start_or_trigger_enumeration() -> Result<()> {
    let plan = Plan::new(APP, b"test")?;
    let ack = &b"ACK\r\n"[..];
    for split in 1..ack.len() {
        let mut link = Mock::default();
        link.fragments.extend([ack, ack, ack, &ack[..split], &[]]);
        let error =
            check_start(program(&mut link, &plan), || panic!("start never sent")).unwrap_err();
        assert!(error.to_string().contains("CRC32 verification failed"));
        assert!(link.sent.ends_with(plan.crc_request().as_bytes()));
    }
    Ok(())
}

#[test]
fn fragmented_responses_require_the_complete_frame() {
    for frame in [b"ACK\r\n", b"ERR\r\n"] {
        for split in 1..frame.len() {
            let mut link = Mock::default();
            link.fragments.extend([&frame[..split], &frame[split..]]);
            let result = command(&mut link, "S#", 1);
            assert_eq!(link.reads, [2, 2]);
            if frame == b"ERR\r\n" {
                assert!(result.unwrap_err().to_string().contains("rejected"));
            } else {
                result.unwrap();
            }
            let mut truncated = Mock::default();
            truncated.fragments.extend([&frame[..split], &frame[..0]]);
            assert!(command(&mut truncated, "S#", 1).is_err());
        }
    }
}

#[test]
fn queued_data_blocks_the_next_command() -> Result<()> {
    let plan = Plan::new(APP, b"test")?;
    for (at, sent) in [(0, 0), (1, 19), (2, 29), (3, 52), (4, 80)] {
        let mut link = Mock {
            pending_after: Some(at),
            ..Mock::default()
        };
        assert!(program(&mut link, &plan).is_err());
        assert_eq!(link.sent.len(), sent);
    }
    Ok(())
}

#[test]
fn approval_covers_exact_bytes_and_reviewed_layouts() -> Result<()> {
    let data = vec![0x44; APP - RF + 4];
    let app = Plan::new(APP, &data[APP - RF..])?;
    let combined = Plan::new(RF, &data)?;
    let digest = app.digest();
    app.authorise(&digest, 0x75000)?;
    app.authorise(&digest, 0x77000)?;
    assert!(app.authorise(&digest, 0x76000).is_err());
    assert!(combined.authorise(&digest, 0x75000).is_err());
    assert!(
        Plan::new(APP, b"edit")?
            .authorise(&digest, 0x75000)
            .is_err()
    );
    Ok(())
}

#[test]
fn rejects_unaligned_empty_and_reserved_writes() -> Result<()> {
    assert!(Plan::new(APP, &[]).is_err());
    assert!(Plan::new(APP, &[1, 2, 3]).is_err());
    assert!(Plan::new(APP - 4, &[0; 8]).is_err());
    assert!(Plan::new(RF, &vec![0; APP - RF]).is_err());
    assert!(Plan::new(APP, &vec![0; LIMIT - APP + 4]).is_err());
    for start in [RF, APP] {
        assert!(Plan::new(start, &vec![0; LIMIT - start]).is_err());
        assert!(Plan::new(start, &vec![0; APP + PAGE - start]).is_err());
        assert!(Plan::new(start, &vec![0; APP + PAGE - start + 4]).is_ok());
    }
    let data = vec![0; LIMIT - RF - 4];
    let plan = Plan::new(RF, &data)?;
    assert_eq!(plan.erase_end, LIMIT);
    plan.authorise(&plan.digest(), 0x75000)?;
    Ok(())
}

#[test]
#[ignore = "requires the offline trial images"]
fn capture_application_streams() -> Result<()> {
    let dir = std::path::PathBuf::from(env::var_os("TRIAL_DIR").ok_or("missing trial directory")?);
    let mut probe = Mock::default();
    probe
        .fragments
        .extend([&b"ACK\r\n"[..], b"ERR\r\n", b"ACK\r\n", b"ERR\r\n"]);
    let evidence = identify::compare(&mut probe)?;
    assert!(evidence.historical && evidence.pointer == Some(0x77000));
    assert_eq!(probe.sent, IDENTIFICATION);
    fs::write(dir.join("identity.stream"), probe.sent)?;
    let mut s140 = Mock::default();
    s140.fragments.push_back(b"ACK\r\n");
    identify::compare_s140(&mut s140)?;
    fs::write(dir.join("s140.stream"), s140.sent)?;
    fs::write(dir.join("reinstall.guard"), [])?;
    entry_tests::capture(&dir)?;
    let dock = env::var("DOCK_RECOVERY").as_deref() == Ok("1");
    let gateway = env::var("PAGED_TRIAL").as_deref() == Ok("1")
        && dir.join("clock-build/scanner.dock").is_file();
    let capture = env::var("HALF_CAPTURE").as_deref() == Ok("1");
    fs::write(dir.join("prior.stream"), [])?;
    fs::write(dir.join("prior.crc"), [])?;
    for (file, skip) in [("application", 0), ("stock", APP - RF)]
        .into_iter()
        .chain(capture.then_some(("prior", 0)))
    {
        let image = fs::read(dir.join(format!("{file}.bin")))?;
        let mut plan = Plan::new(APP, &image[skip..])?;
        if gateway && file != "prior" {
            let original = fs::read(dir.join("prior.bin"))?;
            let installed = Plan::new(APP, &original)?;
            assert_eq!(installed.digest(), guarded::Mode::PagedDockReturn.digest());
            plan = plan.restoring_from(&installed)?;
        }
        if file != "application" && env::var("RF_INTEGRATED").as_deref() == Ok("1") {
            let source = fs::read(dir.join("application.bin"))?;
            let installed = Plan::new(APP, &source)?;
            let mode = if env::var("BLE_CONFIG").as_deref() == Ok("1") {
                guarded::Mode::BleConfig
            } else if env::var("DOCK_BATTERY").as_deref() == Ok("1") {
                guarded::Mode::BatteryTrace
            } else if dock {
                guarded::Mode::Dock
            } else {
                guarded::Mode::Integrated
            };
            assert_eq!(installed.digest(), mode.digest());
            plan = plan.restoring_from(&installed)?;
        }
        let mut link = Mock::default();
        program(&mut link, &plan)?;
        capture_guard(&dir, file, &plan, &link.sent)?;
        fs::write(dir.join(format!("{file}.stream")), link.sent)?;
        let mut combined = fs::read(dir.join("rf.bin"))?;
        combined.extend_from_slice(plan.data);
        fs::write(
            dir.join(format!("{file}.crc")),
            Plan::new(RF, &combined)?.crc_request(),
        )?;
    }
    Ok(())
}

const IDENTIFICATION: &[u8; 112] = b"C00077000,00006f54,080f9450#\
                                     C00000ff8,00000004,02b9676b#\
                                     C00000ff8,00000004,3af4218b#\
                                     C00000ff8,00000004,ffffffff#";

fn identification_args(line: &str) -> Vec<std::ffi::OsString> {
    line.split_whitespace()
        .map(std::ffi::OsString::from)
        .collect()
}

#[test]
fn identification_rejects_other_modes_and_custom_fields() {
    let args = identification_args;
    assert_eq!(identify::port(&args("--identify-crc")).unwrap(), None);
    assert_eq!(
        identify::port(&args("--identify-crc --port ttyACM1")).unwrap(),
        Some("ttyACM1")
    );
    for line in [
        "--identify-crc --port",
        "--identify-crc --port --write",
        "--identify-crc --port ttyACM0 --combined",
        "--identify-crc --port ttyACM0 --write ttyACM0 hash word",
        "--identify-crc --elf file",
        "--identify-crc 00077000 00006f54 080f9450",
        "release radio --identify-crc",
        "--identify-crc --port ttyACM0 --port ttyACM1",
    ] {
        assert!(identify::port(&args(line)).is_err(), "{line}");
    }
}

#[test]
fn s140_uses_one_fixed_comparison_without_loader_entry_or_retries() {
    let args = identification_args;
    assert_eq!(identify::port(&args("--identify-s140")).unwrap(), None);
    assert_eq!(
        identify::port(&args("--identify-s140 --port ttyACM1")).unwrap(),
        Some("ttyACM1")
    );
    for suffix in [
        "--write",
        "--port x --write",
        "--port --identify-crc",
        "--port x --start",
        "0x1000",
    ] {
        assert!(identify::port(&args(&format!("--identify-s140 {suffix}"))).is_err());
    }
    for response in [
        b"ACK\r\n".as_slice(),
        b"ERR\r\n",
        b"ACK",
        b"unexpected",
        b"",
    ] {
        let mut link = Mock::default();
        link.fragments.extend(response.chunks(2));
        link.fragments.push_back(b"");
        assert_eq!(
            identify::compare_s140(&mut link).is_ok(),
            response == b"ACK\r\n"
        );
        assert_eq!(link.sent, b"C00001000,00025634,f49eac19#");
    }
}

#[test]
fn identification_only_compares_fixed_known_values() {
    for bits in 0u8..16 {
        let mut link = Mock::default();
        for i in 0..4 {
            let frame = if bits & (1 << i) != 0 {
                b"ACK\r\n"
            } else {
                b"ERR\r\n"
            };
            link.fragments.extend([&frame[..2], &frame[2..]]);
        }
        let result = identify::compare(&mut link);
        assert!(IDENTIFICATION.starts_with(&link.sent));
        let pointers = bits >> 1;
        if pointers.count_ones() > 1 {
            assert!(result.is_err());
            assert_eq!(link.sent.len(), if pointers & 3 == 3 { 84 } else { 112 });
        } else {
            let evidence = result.unwrap();
            assert_eq!(link.sent, IDENTIFICATION);
            assert_eq!(evidence.historical, bits & 1 == 1);
            assert_eq!(evidence.matches_historical_layout(), bits == 0b0101);
            assert_eq!(
                evidence.pointer,
                match pointers {
                    0 => None,
                    1 => Some(0x75000),
                    2 => Some(0x77000),
                    4 => Some(u32::MAX),
                    _ => unreachable!(),
                }
            );
        }
    }
}

#[test]
fn identification_aborts_on_incomplete_or_unexpected_input() {
    for i in 0..4 {
        for reply in [
            b"".as_slice(),
            b"A",
            b"ERR\r",
            b"NO",
            b"ACK\r\n!",
            b"ERR\r\n!",
        ] {
            let mut link = Mock::default();
            link.fragments
                .extend(std::iter::repeat_n(b"ERR\r\n".as_slice(), i));
            link.fragments.extend([reply, &[]]);
            assert!(identify::compare(&mut link).is_err());
            assert_eq!(link.sent, &IDENTIFICATION[..28 * (i + 1)]);
        }
    }
    for n in 0..=4 {
        let mut link = Mock {
            pending_after: Some(n),
            ..Mock::default()
        };
        link.fragments.extend([b"ERR\r\n".as_slice(); 4]);
        assert!(identify::compare(&mut link).is_err());
        assert_eq!(link.sent, &IDENTIFICATION[..28 * n]);
    }
}

fn capture_guard(dir: &Path, file: &str, plan: &Plan<'_>, transfer: &[u8]) -> Result<()> {
    use guarded::{Guard, Mode};
    let stock = fs::read(dir.join("stock.bin"))?;
    let mode = if file == "stock" {
        Mode::Rollback
    } else if env::var("BLE_CONFIG").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::BleReturn
        } else {
            Mode::BleConfig
        }
    } else if env::var("DOCK_BATTERY").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::BatteryReturn
        } else {
            Mode::BatteryTrace
        }
    } else if env::var("DOCK_RECOVERY").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::DockReturn
        } else {
            Mode::Dock
        }
    } else if env::var("RF_INTEGRATED").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::IntegratedReturn
        } else {
            Mode::Integrated
        }
    } else if env::var("RF_RUNTIME").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::RuntimeReturn
        } else {
            Mode::Runtime
        }
    } else if env::var("RF_CONTROLLER").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::ContinuousReturn
        } else {
            Mode::Continuous
        }
    } else if env::var("RF_TYPING").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::RfReturn
        } else {
            Mode::RfTyping
        }
    } else if env::var("PAGED_TRIAL").as_deref() == Ok("1")
        && dir.join("clock-build/scanner.dock").is_file()
    {
        if file == "prior" {
            Mode::PagedDockReturn
        } else {
            Mode::PagedDock
        }
    } else if env::var("PAGED_TRIAL").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::PagedReturn
        } else {
            Mode::Paged
        }
    } else if env::var("KEYHOARDER_SURVEY").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::KhReturn
        } else {
            Mode::KhSurvey
        }
    } else if env::var("PAIRING_SURVEY").as_deref() == Ok("1") {
        Mode::Survey
    } else if env::var("RADIO_TRIAL").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::RadioReturn
        } else {
            Mode::RadioTrial
        }
    } else if env::var("RECOVERY_UPDATE").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::UndoRescueUpdate
        } else {
            Mode::UpdateRescue
        }
    } else if env::var("HALF_RECOVERY").as_deref() == Ok("1") {
        if file == "prior" {
            Mode::ExitRescue
        } else {
            Mode::Rescue
        }
    } else if file == "prior" {
        Mode::Return
    } else if env::var("HALF_CAPTURE").as_deref() == Ok("1") {
        Mode::Capture
    } else if env::var("UPGRADE").as_deref() == Ok("1") {
        Mode::Upgrade
    } else if env::var("FIRST_SAVE").as_deref() == Ok("1") {
        Mode::Persistence(guarded::review_digest(&env::var("REVIEW_SHA256")?)?)
    } else if env::var("SETTINGS_DIAGNOSTICS").as_deref() == Ok("1") {
        Mode::Settings
    } else {
        Mode::Trial
    };
    let guard = Guard::new(mode, &stock)?;
    let ready = || {
        let mut link = Mock::default();
        link.fragments
            .extend([&b"ACK\r\n"[..], b"ERR\r\n", b"ACK\r\n", b"ERR\r\n"]);
        link
    };
    let mut prefix = ready();
    guard.preflight(&mut prefix)?;
    assert!(prefix.sent.starts_with(IDENTIFICATION));
    assert_eq!(
        prefix.sent.len(),
        if mode == Mode::Rollback { 140 } else { 168 }
    );
    if matches!(
        mode,
        Mode::Settings
            | Mode::Persistence(_)
            | Mode::Upgrade
            | Mode::Capture
            | Mode::Return
            | Mode::Rescue
            | Mode::ExitRescue
            | Mode::UpdateRescue
            | Mode::UndoRescueUpdate
            | Mode::RadioTrial
            | Mode::RadioReturn
            | Mode::RfTyping
            | Mode::Continuous
            | Mode::BatteryTrace
            | Mode::Dock
            | Mode::Integrated
            | Mode::Runtime
            | Mode::BleConfig
            | Mode::PagedDock
            | Mode::Paged
            | Mode::RfReturn
            | Mode::ContinuousReturn
            | Mode::BatteryReturn
            | Mode::DockReturn
            | Mode::IntegratedReturn
            | Mode::RuntimeReturn
            | Mode::BleReturn
            | Mode::PagedDockReturn
            | Mode::PagedReturn
            | Mode::KhSurvey
            | Mode::KhReturn
    ) {
        let returning = matches!(
            mode,
            Mode::Return
                | Mode::ExitRescue
                | Mode::UndoRescueUpdate
                | Mode::RadioReturn
                | Mode::RfReturn
                | Mode::ContinuousReturn
                | Mode::BatteryReturn
                | Mode::DockReturn
                | Mode::IntegratedReturn
                | Mode::RuntimeReturn
                | Mode::BleReturn
                | Mode::PagedDockReturn
                | Mode::PagedReturn
                | Mode::KhReturn
        );
        let source = if returning {
            "application.bin"
        } else {
            "prior.bin"
        };
        let bytes = fs::read(dir.join(source))?;
        let prior = Plan::new(APP, &bytes)?;
        let installed = match mode {
            Mode::Settings => Mode::Trial.digest(),
            Mode::Persistence(_) => Mode::Settings.digest(),
            Mode::Capture | Mode::Rescue => Mode::Upgrade.digest(),
            Mode::ExitRescue | Mode::UndoRescueUpdate => Mode::Rescue.digest(),
            Mode::UpdateRescue => Mode::UndoRescueUpdate.digest(),
            Mode::BatteryTrace => Mode::BatteryReturn.digest(),
            Mode::BatteryReturn => Mode::BatteryTrace.digest(),
            Mode::DockReturn => Mode::Dock.digest(),
            Mode::Dock => Mode::DockReturn.digest(),
            Mode::IntegratedReturn => Mode::Integrated.digest(),
            Mode::Integrated => Mode::IntegratedReturn.digest(),
            Mode::RuntimeReturn => Mode::Runtime.digest(),
            Mode::Runtime => Mode::RuntimeReturn.digest(),
            Mode::ContinuousReturn => Mode::Continuous.digest(),
            Mode::Continuous => Mode::ContinuousReturn.digest(),
            Mode::RfReturn => Mode::RfTyping.digest(),
            Mode::RfTyping => Mode::RfReturn.digest(),
            Mode::BleReturn => Mode::BleConfig.digest(),
            Mode::BleConfig => Mode::BleReturn.digest(),
            Mode::PagedDockReturn => Mode::PagedDock.digest(),
            Mode::PagedDock => Mode::PagedDockReturn.digest(),
            Mode::PagedReturn => Mode::Paged.digest(),
            Mode::Paged => Mode::PagedReturn.digest(),
            Mode::KhReturn => Mode::KhSurvey.digest(),
            Mode::KhSurvey => Mode::KhReturn.digest(),
            Mode::RadioTrial => Mode::RadioReturn.digest(),
            Mode::RadioReturn => Mode::RadioTrial.digest(),
            Mode::Return => Mode::Capture.digest(),
            Mode::Upgrade => guarded::INSTALLED_HID_SHA256,
            _ => unreachable!(),
        };
        assert_eq!(prior.digest(), installed);
        if returning {
            fs::write(dir.join("reinstall.guard"), &prefix.sent)?;
        }
        if matches!(
            mode,
            Mode::Upgrade
                | Mode::Capture
                | Mode::Return
                | Mode::Rescue
                | Mode::ExitRescue
                | Mode::UpdateRescue
                | Mode::UndoRescueUpdate
                | Mode::RadioTrial
                | Mode::RadioReturn
        ) {
            match mode {
                Mode::RadioTrial => assert_eq!(plan.erase_end, 0x53000),
                Mode::RadioReturn => assert_eq!(plan.erase_end, 0x53000),
                _ => assert!(plan.erase_end <= 0x49000),
            }
        }
        if let Mode::Persistence(digest) = mode {
            assert_eq!(plan.erase_end, 0x49000);
            assert_eq!(plan.data.len(), 0x489b8 - APP);
            let reinstall = Guard::new(Mode::Reinstall(digest), &stock)?;
            let mut again = ready();
            reinstall.preflight(&mut again)?;
            assert!(again.sent.ends_with(plan.crc_request().as_bytes()));
            assert_eq!(again.sent[..140], prefix.sent[..140]);
            let mut full = ready();
            reinstall.execute(&mut full, plan, digest, || Ok(()))?;
            assert_eq!(
                full.sent.strip_prefix(again.sent.as_slice()),
                Some(transfer)
            );
            fs::write(dir.join("reinstall.guard"), &again.sent)?;
            assert!(
                Guard::new(Mode::Settings, &stock)?
                    .execute(&mut Mock::default(), plan, mode.digest(), || Ok(()))
                    .is_err()
            );
        }
        assert!(prefix.sent.ends_with(prior.crc_request().as_bytes()));
        let mut wrong = ready();
        assert!(
            guard
                .execute(&mut wrong, &prior, mode.digest(), || Ok(()))
                .is_err()
        );
        assert!(wrong.sent.is_empty());
    }
    fs::write(dir.join(format!("{file}.guard")), &prefix.sent)?;
    if matches!(
        mode,
        Mode::Survey
            | Mode::RfTyping
            | Mode::Continuous
            | Mode::BatteryTrace
            | Mode::Dock
            | Mode::Integrated
            | Mode::Runtime
            | Mode::BleConfig
            | Mode::PagedDock
            | Mode::Paged
            | Mode::RfReturn
            | Mode::ContinuousReturn
            | Mode::BatteryReturn
            | Mode::DockReturn
            | Mode::IntegratedReturn
            | Mode::RuntimeReturn
            | Mode::BleReturn
            | Mode::PagedDockReturn
            | Mode::PagedReturn
            | Mode::KhSurvey
            | Mode::KhReturn
    ) {
        let mut damaged = plan.data.to_vec();
        damaged[0x100] ^= 1;
        let mut port = Mock::default();
        assert!(
            guard
                .execute(&mut port, &Plan::new(APP, &damaged)?, mode.digest(), || Ok(
                    ()
                ))
                .is_err()
        );
        assert!(port.sent.is_empty());
    }
    let attempt = |link: &mut Mock| guard.execute(link, plan, mode.digest(), || Ok(()));
    let mut link = ready();
    if plan.digest() != mode.digest() {
        assert!(attempt(&mut link).is_err() && link.sent.is_empty());
        assert!(mode == Mode::Trial);
        assert_ne!(env::var("N2_REBOOT").as_deref(), Ok("1"));
        return Ok(());
    }
    attempt(&mut link)?;
    assert_eq!(
        link.sent.strip_prefix(prefix.sent.as_slice()),
        Some(transfer)
    );
    let mut stale = ready();
    stale.pending_after = Some(prefix.reads.len());
    assert!(attempt(&mut stale).is_err());
    assert_eq!(stale.sent, prefix.sent);
    let mut corrupt = ready();
    corrupt.fault = Some((link.reads.len() - 1, b"ERR\r\n"));
    assert!(attempt(&mut corrupt).is_err());
    assert_eq!(corrupt.sent, link.sent.strip_suffix(b"S#").unwrap());
    let mut swapped = ready();
    assert!(
        guard
            .execute(&mut swapped, plan, mode.digest(), || Err(
                "reconnected".into()
            ))
            .is_err()
    );
    assert_eq!(swapped.sent, prefix.sent);
    for i in 0..prefix.reads.len() {
        for bad in [&b""[..], b"ACK\r", b"ACK\r\n!", b"ERR\r\n", b"ACK\r\n"] {
            let mut failed = ready();
            failed.fragments.resize(prefix.reads.len(), b"ACK\r\n");
            if failed.fragments[i] == bad {
                continue;
            }
            failed.fragments.truncate(i);
            failed.fragments.push_back(bad);
            failed.fragments.push_back(b"");
            let error = attempt(&mut failed).unwrap_err().to_string();
            assert!(error.starts_with("Guard failed before erase."), "{error}");
            assert!(prefix.sent.starts_with(&failed.sent));
            if i >= 4 {
                assert_eq!(failed.sent.len(), 28 * (i + 1), "{i} {bad:?}");
                let name = if i == 4 { "RF prefix" } else { "application" };
                assert!(error.contains(name), "{error}");
            }
        }
    }
    let mut second = ready();
    second.fragments[0] = b"ERR\r\n";
    assert!(attempt(&mut second).is_err());
    assert_eq!(second.sent, IDENTIFICATION);
    Ok(())
}

fn synthetic_stock() -> Vec<u8> {
    let mut stock = vec![0x11; APP - RF];
    stock.extend_from_slice(&[0x22; 8]);
    stock
}

fn rf_request(stock: &[u8]) -> String {
    format!("C00027000,00007000,{:08x}#", crc32(&stock[..APP - RF]))
}

fn persistence_image() -> Vec<u8> {
    (0..0x489b8 - APP).map(|i| (i % 251) as u8).collect()
}

fn guard_replies() -> Mock {
    let mut link = Mock::default();
    link.fragments
        .extend([&b"ACK\r\n"[..], b"ERR\r\n", b"ACK\r\n", b"ERR\r\n"]);
    link
}

#[test]
fn persistence_guard_requires_the_fourth_trial_before_erasing() -> Result<()> {
    use guarded::{Guard, Mode};
    let stock = synthetic_stock();
    let image = persistence_image();
    let plan = Plan::new(APP, &image)?;
    let digest: &'static str = plan.digest().leak();
    let guard = Guard::synthetic(Mode::Persistence(digest), &stock)?;
    assert_eq!(
        guard.source().unwrap().0.as_bytes(),
        b"C0002e000,000183b0,0c985ff7#"
    );
    let mut prefix = guard_replies();
    guard.preflight(&mut prefix)?;
    let mut expected = IDENTIFICATION.to_vec();
    expected.extend_from_slice(rf_request(&stock).as_bytes());
    expected.extend_from_slice(b"C0002e000,000183b0,0c985ff7#");
    assert_eq!(prefix.sent, expected);
    assert_eq!(prefix.reads.len(), 6);

    let mut link = guard_replies();
    guard.execute(&mut link, &plan, digest, || Ok(()))?;
    let transfer = link.sent.strip_prefix(expected.as_slice()).unwrap();
    assert!(transfer.starts_with(b"E0002e000,0001b000#U00001000#"));
    assert!(plan.crc_request().starts_with("C0002e000,0001a9b8,"));
    assert!(transfer.ends_with(format!("{}S#", plan.crc_request()).as_bytes()));
    assert_eq!(link.reads.len(), 6 + 1 + 2 * 27 + 2);
    Ok(())
}

#[test]
fn persistence_guard_stops_at_the_failing_comparison() -> Result<()> {
    use guarded::{Guard, Mode};
    let stock = synthetic_stock();
    let image = persistence_image();
    let plan = Plan::new(APP, &image)?;
    let digest: &'static str = plan.digest().leak();
    let guard = Guard::synthetic(Mode::Persistence(digest), &stock)?;
    let attempt = |link: &mut Mock| guard.execute(link, &plan, digest, || Ok(()));
    const BASE: [&[u8]; 6] = [
        b"ACK\r\n", b"ERR\r\n", b"ACK\r\n", b"ERR\r\n", b"ACK\r\n", b"ACK\r\n",
    ];
    for (index, sent, name) in [
        (0, 112, "historical N2 code and MBR pointer"),
        (4, 140, "RF prefix not confirmed"),
        (5, 168, "fourth trial application not confirmed"),
    ] {
        for bad in [
            &b"ERR\r\n"[..],
            b"",
            b"ACK\n",
            b"ACK\r\n!",
            b"NO",
            b"ERR\r\nA",
        ] {
            let mut link = Mock::default();
            let mut replies = BASE;
            replies[index] = bad;
            link.fragments.extend(replies);
            link.fragments.push_back(b"");
            let error = attempt(&mut link).unwrap_err().to_string();
            assert!(error.starts_with("Guard failed before erase."), "{error}");
            let clean = bad == b"ERR\r\n";
            if clean {
                assert!(error.contains(name), "{index} {error}");
            }
            let expected = if clean || index > 0 { sent } else { 28 };
            assert_eq!(link.sent.len(), expected, "{index} {bad:?}");
            assert!(!link.sent.contains(&b'E'), "{index} {bad:?}");
        }
    }
    let mut wrong_pointer = Mock::default();
    wrong_pointer
        .fragments
        .extend([&b"ACK\r\n"[..], b"ACK\r\n", b"ERR\r\n", b"ERR\r\n"]);
    assert!(attempt(&mut wrong_pointer).is_err());
    assert_eq!(wrong_pointer.sent, IDENTIFICATION);
    let mut erased = Mock::default();
    erased
        .fragments
        .extend([&b"ACK\r\n"[..], b"ERR\r\n", b"ERR\r\n", b"ACK\r\n"]);
    assert!(attempt(&mut erased).is_err());
    assert_eq!(erased.sent, IDENTIFICATION);
    for n in 0..=6 {
        let mut pending = guard_replies();
        pending.pending_after = Some(n);
        assert!(attempt(&mut pending).is_err());
        assert_eq!(pending.sent.len(), 28 * n);
    }
    let mut reconnected = guard_replies();
    assert!(
        guard
            .execute(&mut reconnected, &plan, digest, || Err("changed".into()))
            .unwrap_err()
            .to_string()
            .contains("changed")
    );
    assert_eq!(reconnected.sent.len(), 168);
    Ok(())
}

#[test]
fn persistence_guard_accepts_only_the_pinned_image_and_bounds() -> Result<()> {
    use guarded::{Guard, Mode};
    let stock = synthetic_stock();
    let image = persistence_image();
    let plan = Plan::new(APP, &image)?;
    let digest: &'static str = plan.digest().leak();
    let guard = Guard::synthetic(Mode::Persistence(digest), &stock)?;
    let reject = |guard: &Guard<'_>, plan: &Plan<'_>, digest: &str| {
        let mut link = guard_replies();
        assert!(guard.execute(&mut link, plan, digest, || Ok(())).is_err());
        assert!(link.sent.is_empty());
    };
    reject(&guard, &plan, &plan.digest().to_uppercase());
    reject(&guard, &plan, Mode::Settings.digest());
    let settings = Guard::synthetic(Mode::Settings, &stock)?;
    reject(&settings, &plan, digest);
    reject(&settings, &plan, Mode::Settings.digest());
    reject(&Guard::synthetic(Mode::Trial, &stock)?, &plan, digest);
    reject(&Guard::synthetic(Mode::Rollback, &stock)?, &plan, digest);
    let mut combined = vec![0x11; APP - RF];
    combined.extend_from_slice(&image);
    let rf_plan = Plan::new(RF, &combined)?;
    reject(&guard, &rf_plan, &rf_plan.digest());
    for len in [
        0x489b8 - APP - 4,
        0x489b8 - APP + 4,
        0x489b8 - APP - PAGE,
        8,
    ] {
        let other: Vec<u8> = (0..len).map(|i| (i % 241) as u8).collect();
        let plan = Plan::new(APP, &other)?;
        let digest: &'static str = plan.digest().leak();
        let guard = Guard::synthetic(Mode::Persistence(digest), &stock)?;
        reject(&guard, &plan, digest);
        let mut link = guard_replies();
        assert!(
            Guard::synthetic(Mode::Settings, &stock)?
                .execute(&mut link, &plan, digest, || Ok(()))
                .is_err()
        );
        assert!(link.sent.is_empty());
    }
    let mut link = guard_replies();
    guard.execute(&mut link, &plan, digest, || Ok(()))?;
    assert_eq!(
        link.sent.len(),
        168 + plan.data.len() + 19 + 27 * 29 + 28 + 2
    );
    Ok(())
}

const PERSISTENCE_CRC: &[u8; 28] = b"C0002e000,0001a9b8,483f2822#";

#[test]
fn reinstall_requires_the_same_persistence_build_installed() -> Result<()> {
    use guarded::{Guard, Mode};
    let stock = synthetic_stock();
    let image = persistence_image();
    let plan = Plan::new(APP, &image)?;
    let digest: &'static str = plan.digest().leak();
    let guard = Guard::synthetic(Mode::Reinstall(digest), &stock)?;
    let mut prefix = guard_replies();
    guard.preflight(&mut prefix)?;
    let mut expected = IDENTIFICATION.to_vec();
    expected.extend_from_slice(rf_request(&stock).as_bytes());
    expected.extend_from_slice(PERSISTENCE_CRC);
    assert_eq!(prefix.sent, expected);
    let mut link = guard_replies();
    let error = guard
        .execute(&mut link, &plan, digest, || Ok(()))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("differs from the installed persistence CRC"),
        "{error}"
    );
    assert!(link.sent.is_empty());
    for (index, bad) in [(5, &b"ERR\r\n"[..]), (5, b""), (4, b"ERR\r\n")] {
        let mut link = Mock::default();
        let mut replies: [&[u8]; 6] = [
            b"ACK\r\n", b"ERR\r\n", b"ACK\r\n", b"ERR\r\n", b"ACK\r\n", b"ACK\r\n",
        ];
        replies[index] = bad;
        link.fragments.extend(replies);
        link.fragments.push_back(b"");
        assert!(guard.preflight(&mut link).is_err());
        assert_eq!(link.sent, expected[..28 * (index + 1)]);
    }
    let mut settings = guard_replies();
    assert!(
        Guard::synthetic(Mode::Settings, &stock)?
            .execute(&mut settings, &plan, digest, || Ok(()))
            .is_err()
    );
    assert!(settings.sent.is_empty());
    Ok(())
}

#[test]
fn upgrade_requires_the_installed_hid_build_and_the_pinned_image() -> Result<()> {
    use guarded::{Guard, Mode};
    let stock = synthetic_stock();
    for (mode, crc) in [
        (Mode::Upgrade, "C0002e000,00014878,0019b822#"),
        (Mode::Capture, "C0002e000,00014cb0,d54abd9a#"),
        (Mode::Return, "C0002e000,000176d0,48ce1e26#"),
        (Mode::Rescue, "C0002e000,00014cb0,d54abd9a#"),
        (Mode::ExitRescue, "C0002e000,00019bd0,319d4fa5#"),
        (Mode::UpdateRescue, "C0002e000,00019550,4689216f#"),
        (Mode::UndoRescueUpdate, "C0002e000,00019bd0,319d4fa5#"),
        (Mode::RadioTrial, "C0002e000,000247b8,6b605211#"),
        (Mode::RadioReturn, "C0002e000,00024690,cd99466d#"),
        (Mode::BatteryTrace, "C0002e000,0002bc58,f947bfad#"),
        (Mode::BatteryReturn, "C0002e000,0002be58,bb441766#"),
        (Mode::Dock, "C0002e000,0002bcb8,0181bdfc#"),
        (Mode::DockReturn, "C0002e000,0002bde8,ba1899e0#"),
        (Mode::PagedDock, "C0002e000,0002bde8,ba1899e0#"),
        (Mode::PagedDockReturn, "C0002e000,0001c028,dafb26de#"),
    ] {
        let guard = Guard::synthetic(mode, &stock)?;
        let mut prefix = guard_replies();
        guard.preflight(&mut prefix)?;
        let mut expected = IDENTIFICATION.to_vec();
        expected.extend_from_slice(rf_request(&stock).as_bytes());
        expected.extend_from_slice(crc.as_bytes());
        assert_eq!(prefix.sent, expected);
        for image in [
            persistence_image(),
            vec![0x5a; 0x14cb0],
            vec![0x5a; 0x176d0],
        ] {
            let plan = Plan::new(APP, &image)?;
            let mut link = guard_replies();
            assert!(
                guard
                    .execute(&mut link, &plan, mode.digest(), || Ok(()))
                    .is_err()
            );
            assert!(link.sent.is_empty());
        }
    }
    Ok(())
}

fn start_replies(installed: usize) -> Mock {
    let mut link = guard_replies();
    link.fragments.extend([&b"ACK\r\n"[..]; 1]);
    for _ in 0..installed {
        link.fragments.push_back(b"ERR\r\n");
    }
    link.fragments.push_back(b"ACK\r\n");
    link
}

#[test]
fn verified_start_compares_then_starts_without_writing() -> Result<()> {
    use guarded::{Guard, Mode, known_applications, verified_start};
    let stock = synthetic_stock();
    let guard = Guard::synthetic(Mode::Rollback, &stock)?;
    let stock_plan = Plan::new(APP, &stock[APP - RF..])?;
    let known = known_applications(&stock_plan);
    assert_eq!(known[0].0, "C0002e000,00014cb0,d54abd9a#");
    assert_eq!(known[1].0, "C0002e000,00014878,0019b822#");
    assert_eq!(known[2].0, "C0002e000,00017778,a14167c5#");
    assert_eq!(known[3].0, "C0002e000,00017538,b7fbe253#");
    assert_eq!(known[4].0, "C0002e000,00017468,20e99ef4#");
    assert!(known[..5].iter().all(|k| k.2 == enumeration::Profile::Hid));
    assert_eq!(known[5].0.as_bytes(), PERSISTENCE_CRC);
    assert_eq!(known[6].0, "C0002e000,000183b0,0c985ff7#");
    let mut prefix = IDENTIFICATION.to_vec();
    prefix.extend_from_slice(rf_request(&stock).as_bytes());
    assert_eq!(known[7].0, "C0002e000,000176d0,48ce1e26#");
    assert_eq!(known[8].0, "C0002e000,00018350,049a36b5#");
    assert_eq!(known[9].0, "C0002e000,00018d98,ad66904f#");
    assert_eq!(known[10].0, "C0002e000,00018ef0,c107bbbc#");
    assert_eq!(known[11].0, "C0002e000,00019168,d5bae8ba#");
    assert_eq!(known[12].0, "C0002e000,00019270,977d1eb7#");
    assert_eq!(known[13].0, "C0002e000,00019550,4689216f#");
    assert_eq!(known[14].0, "C0002e000,00019bd0,319d4fa5#");
    assert_eq!(known[15].0, "C0002e000,0001b9d0,5f469079#");
    assert_eq!(known[16].0, "C0002e000,0001bbe0,6c9ce380#");
    assert_eq!(known[17].0, "C0002e000,000219d8,ce715a62#");
    assert_eq!(known[18].0, "C0002e000,000218f8,7a2c681e#");
    assert_eq!(known[19].0, "C0002e000,00021be0,969eb983#");
    assert_eq!(known[20].0, "C0002e000,00021d18,6c42a6a8#");
    assert_eq!(known[21].0, "C0002e000,00023d40,8f331cc9#");
    assert_eq!(known[22].0, "C0002e000,00023840,f5c2d72f#");
    assert_eq!(known[23].0, "C0002e000,000247b8,6b605211#");
    assert_eq!(known[24].0, "C0002e000,00024690,cd99466d#");
    assert_eq!(known[25].0, "C0002e000,00026e20,086642f3#");
    assert_eq!(known[26].0, "C0002e000,00026e40,84b32c9f#");
    assert_eq!(known[27].0, "C0002e000,00026f38,9764dae5#");
    assert_eq!(known[28].0, "C0002e000,00027198,e571eeac#");
    for installed in 0..known.len() {
        let mut link = start_replies(installed);
        let profile = verified_start(&guard, &mut link, || Ok(()))?;
        let mut expected = prefix.clone();
        for (request, _, _) in &known[..=installed] {
            expected.extend_from_slice(request.as_bytes());
        }
        expected.extend_from_slice(b"S#");
        assert_eq!(link.sent, expected);
        assert_eq!(profile, known[installed].2);
    }
    let mut unknown = start_replies(known.len());
    let error = verified_start(&guard, &mut unknown, || Ok(()))
        .unwrap_err()
        .to_string();
    assert!(error.contains("matches no reviewed image"), "{error}");
    assert!(!unknown.sent.ends_with(b"S#"));
    assert_eq!(unknown.sent.len(), prefix.len() + known.len() * 28);
    let mut moved = start_replies(0);
    assert!(verified_start(&guard, &mut moved, || Err("reconnected".into())).is_err());
    assert_eq!(moved.sent.len(), prefix.len() + 28);
    for index in 0..6 {
        for bad in [&b""[..], b"ACK\r", b"ACK\r\n!", b"NO"] {
            let mut link = Mock::default();
            let replies: [&[u8]; 6] = [
                b"ACK\r\n", b"ERR\r\n", b"ACK\r\n", b"ERR\r\n", b"ACK\r\n", b"ACK\r\n",
            ];
            link.fragments.extend(&replies[..index]);
            link.fragments.push_back(bad);
            link.fragments.push_back(b"");
            assert!(verified_start(&guard, &mut link, || Ok(())).is_err());
            assert!(!link.sent.ends_with(b"S#"), "{index} {bad:?}");
        }
    }
    for at in 0..=6 {
        let mut link = start_replies(0);
        link.pending_after = Some(at);
        assert!(verified_start(&guard, &mut link, || Ok(())).is_err());
        assert!(!link.sent.ends_with(b"S#"));
    }
    for split in 0..5 {
        let mut link = start_replies(0);
        link.fragments.push_back(&b"ACK\r\n"[..split]);
        link.fragments.push_back(b"");
        let error = verified_start(&guard, &mut link, || Ok(())).unwrap_err();
        assert!(error.is::<LostStart>(), "{split} {error}");
    }
    let mut written = Mock::default();
    written.fragments.extend(start_replies(0).fragments);
    verified_start(&guard, &mut written, || Ok(()))?;
    assert!(
        !written
            .sent
            .windows(1)
            .any(|w| matches!(w[0], b'E' | b'U' | b'W'))
    );
    Ok(())
}

#[test]
fn the_shared_loader_script_sends_what_the_guarded_installer_sends() -> Result<()> {
    use guarded::{Guard, Mode};
    use neuron_loader::{Image, Op};
    let stock = synthetic_stock();
    let mut bytes = vec![0x5a; 2 * PAGE + 16];
    bytes[..4].copy_from_slice(&0x2002_0000u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&0x0002_e101u32.to_le_bytes());
    let image = Image::from_bin(&bytes).map_err(|f| f.text())?;
    let plan = Plan::new(APP, image.bytes())?;
    let mut link = guard_replies();
    link.fragments.extend([&b"ACK\r\n"[..]; 10]);
    Guard::synthetic(Mode::Rollback, &stock)?.preflight(&mut link)?;
    program(&mut link, &plan)?;
    let mut script = Vec::new();
    for op in neuron_loader::script(&image) {
        match op {
            Op::Ask { text, .. } if text.starts_with("C00027000,") => {
                script.extend_from_slice(rf_request(&stock).as_bytes());
            }
            Op::Ask { text, .. } => script.extend_from_slice(text.as_bytes()),
            Op::Data(range) => script.extend_from_slice(&image.bytes()[range]),
            Op::Settle => {}
        }
    }
    assert_eq!(link.sent, script);
    Ok(())
}

#[test]
fn a_matching_controller_starts_without_an_erase_only_after_all_checks() -> Result<()> {
    let stock = synthetic_stock();
    let guard = guarded::Guard::synthetic(guarded::Mode::Rollback, &stock)?;
    let mut link = guard_replies();
    assert!(guarded::start_if_current(&guard, &mut link, || Ok(()))?);
    assert!(link.sent.ends_with(b"00024690,cd99466d#S#"));
    assert!(!link.sent.contains(&b'E'));
    for at in 5..=7 {
        let mut link = guard_replies();
        link.fault = Some((at, b"ERR\r\n"));
        let res = guarded::start_if_current(&guard, &mut link, || Ok(()));
        if at == 7 {
            assert!(!res?);
        } else {
            assert!(res.is_err());
        }
        assert!(!link.sent.ends_with(b"S#"));
    }
    let mut moved = guard_replies();
    assert!(guarded::start_if_current(&guard, &mut moved, || Err("moved".into())).is_err());
    assert!(!moved.sent.ends_with(b"S#"));
    Ok(())
}
