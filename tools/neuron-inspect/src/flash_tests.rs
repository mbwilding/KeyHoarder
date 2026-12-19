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
    for (file, skip) in [("application", 0), ("stock", APP - RF)] {
        let image = fs::read(dir.join(format!("{file}.bin")))?;
        let plan = Plan::new(APP, &image[skip..])?;
        let mut link = Mock::default();
        program(&mut link, &plan)?;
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
