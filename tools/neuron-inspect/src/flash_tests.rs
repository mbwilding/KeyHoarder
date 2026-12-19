#[path = "entry/tests.rs"]
mod entry_tests;
use super::*;
use std::io;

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
    entry_tests::capture(&dir)?;
    for (file, skip) in [("application", 0), ("stock", APP - RF)] {
        let image = fs::read(dir.join(format!("{file}.bin")))?;
        let plan = Plan::new(APP, &image[skip..])?;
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

#[test]
fn identification_rejects_other_modes_and_custom_fields() {
    let args = |line: &str| {
        line.split_whitespace()
            .map(std::ffi::OsString::from)
            .collect::<Vec<_>>()
    };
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
    } else if env::var("FIRST_SAVE").as_deref() == Ok("1") {
        static REVIEW: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let digest = env::var("REVIEW_SHA256")?;
        Mode::Persistence(REVIEW.get_or_init(|| digest))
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
    if matches!(mode, Mode::Settings | Mode::Persistence(_)) {
        let bytes = fs::read(dir.join("prior.bin"))?;
        let prior = Plan::new(APP, &bytes)?;
        let installed = if mode == Mode::Settings {
            Mode::Trial
        } else {
            Mode::Settings
        };
        assert_eq!(prior.digest(), installed.digest());
        if let Mode::Persistence(_) = mode {
            assert_eq!(plan.erase_end, 0x49000);
            assert_eq!(plan.data.len(), 0x489b8 - APP);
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
            assert!(attempt(&mut failed).is_err());
            assert!(prefix.sent.starts_with(&failed.sent));
        }
    }
    let mut second = ready();
    second.fragments[0] = b"ERR\r\n";
    assert!(attempt(&mut second).is_err());
    assert_eq!(second.sent, IDENTIFICATION);
    Ok(())
}

#[test]
fn diagnostics_only_read_rust_identity_and_spi_state() {
    let mut link = Mock::default();
    link.fragments.extend([
        &b"Defy-wireless\r\n.\r\n"[..],
        concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype\r\n.\r\n").as_bytes(),
        b"1 1 1 256 1 3 2 2 2 65535 1 1 1 1 1 2 16 ",
        b"0 0 0 0 0 0 0 0 0 0 0 \r\n.\r\n",
        b"1 \r\n.\r\n",
        b"0 \r\n.\r\n",
    ]);
    spi::inspect(&mut link).unwrap();
    assert_eq!(
        link.sent,
        b"hardware.version\nversion\nhardware.spi\nhardware.sideLeft\nhardware.sideRight\n"
    );
    let mut stock = Mock::default();
    stock
        .fragments
        .extend([&b"Defy-wireless\r\n.\r\n"[..], b"v2.6.0\r\n.\r\n"]);
    assert!(spi::inspect(&mut stock).is_err());
    assert_eq!(stock.sent, b"hardware.version\nversion\n");
    assert!(spi::run(&["--diagnose-spi".into(), "--write".into(), "path".into()]).is_err());
}

fn live_link(replies: &[&'static [u8]]) -> Mock {
    let mut link = Mock::default();
    link.fragments.extend([
        &b"Defy-wireless\r\n.\r\n"[..],
        concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype\r\n.\r\n").as_bytes(),
    ]);
    for reply in replies {
        link.fragments.extend(reply.chunks(64));
    }
    link.fragments.extend([&b"0 \r\n.\r\n"[..]; 2]);
    link
}

#[test]
fn live_spi_requires_two_complete_matching_formats() {
    const SAMPLE: &[u8] = concat!(
        "2 1 1 256 1 3 1 9 0 65535 1 0 0 0 0 3 0 1 9 0 65535 1 0 0 0 0 3 0 ",
        "65520 255 45 0 1 0 1 0 0 1 1 0 10 0 123 0 ",
        "1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 \r\n.\r\n"
    )
    .as_bytes();
    let mut link = live_link(&[SAMPLE, SAMPLE]);
    spi::inspect_with(&mut link, |wait| {
        assert_eq!(wait, std::time::Duration::from_secs(2))
    })
    .unwrap();
    assert_eq!(link.sent,b"hardware.version\nversion\nhardware.spi\nhardware.spi\nhardware.sideLeft\nhardware.sideRight\n");
    for reply in [
        &b"2 1 1 256 1 3 \r\n.\r\n"[..],
        b"1 1 1 256 1 3 1 9 0 65535 1 0 0 0 0 3 0 1 9 0 65535 1 0 0 0 0 3 0 \r\n.\r\n",
    ] {
        let mut link = live_link(&[SAMPLE, reply]);
        assert!(spi::inspect_with(&mut link, |_| {}).is_err());
        assert_eq!(
            link.sent,
            b"hardware.version\nversion\nhardware.spi\nhardware.spi\n"
        );
    }
}

#[test]
#[ignore = "requires registration replay output"]
fn qemu_spi_diagnostics() {
    let log = std::fs::read_to_string(std::env::var_os("SPI_CAPTURE").unwrap())
        .unwrap()
        .leak();
    let replies: Vec<_> = log
        .split("snapshot ")
        .skip(1)
        .map(|part| {
            let end = part.find("\r\n.\r\n").unwrap() + 5;
            &part.as_bytes()[..end]
        })
        .collect();
    assert_eq!(replies.len(), 2);
    let mut link = live_link(&replies);
    spi::inspect_with(&mut link, |_| {}).unwrap();
    assert_eq!(link.sent,b"hardware.version\nversion\nhardware.spi\nhardware.spi\nhardware.sideLeft\nhardware.sideRight\n");
    assert!(link.fragments.is_empty());
}

#[test]
fn settings_diagnostic_reads_only_a_recognised_rust_snapshot() {
    for (reply, valid) in [
        ("1 0x77000 blank blank ", true),
        ("1 0x75000 occupied blank ", true),
        ("1 0x77000 blank occupied ", true),
        ("1 0x75000 occupied occupied ", true),
        ("1 unknown", false),
        ("1 failed", false),
        ("", false),
        ("1 0x76000 blank blank", false),
        ("1 0x77000 blank", false),
        ("2 0x77000 blank blank", false),
        ("1 0x77000 blank unknown", false),
        ("1 0x77000 blank blank extra", false),
    ] {
        let mut link = Mock::default();
        link.fragments.extend([
            &b"Defy-wireless\r\n.\r\n"[..],
            concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype\r\n.\r\n").as_bytes(),
        ]);
        if !reply.is_empty() {
            link.fragments.push_back(reply.as_bytes());
        }
        link.fragments.push_back(b"\r\n.\r\n");
        assert_eq!(spi::settings_pages(&mut link).is_ok(), valid, "{reply}");
        assert_eq!(
            link.sent,
            b"hardware.version\nversion\nhardware.settingsPages\n"
        );
    }
    let mut stock = Mock::default();
    stock
        .fragments
        .extend([&b"Defy-wireless\r\n.\r\n"[..], b"v2.6.0\r\n.\r\n"]);
    assert!(spi::settings_pages(&mut stock).is_err());
    assert_eq!(stock.sent, b"hardware.version\nversion\n");
    assert!(
        spi::run(&[
            "--diagnose-settings".into(),
            "--write".into(),
            "path".into()
        ])
        .is_err()
    );
}
