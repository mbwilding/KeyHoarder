use super::*;
use std::process::{Child, Command, Stdio};

struct Guest {
    process: Child,
    lose_brightness: bool,
    change_on_read: Option<u8>,
}
impl Guest {
    fn start() -> Result<Self> {
        let elf = std::env::var_os("SETTINGS_ELF").ok_or("missing SETTINGS_ELF")?;
        let process = Command::new("timeout")
            .args([
                "30s",
                "qemu-system-arm",
                "-machine",
                "mps2-an386",
                "-nographic",
                "-monitor",
                "none",
                "-serial",
                "none",
                "-nic",
                "none",
                "-no-reboot",
                "-kernel",
            ])
            .arg(elf)
            .args([
                "-chardev",
                "stdio,id=focus,signal=off",
                "-semihosting-config",
                "enable=on,target=native,chardev=focus",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        Ok(Self {
            process,
            lose_brightness: false,
            change_on_read: None,
        })
    }
    fn stop(mut self) -> Result<()> {
        self.write_all(&[0xff])?;
        assert!(self.process.wait()?.success());
        Ok(())
    }
}
impl Drop for Guest {
    fn drop(&mut self) {
        if let Some(mut stdin) = self.process.stdin.take() {
            let _ = stdin.write_all(&[0xff]);
        }
        let _ = self.process.wait();
    }
}
impl Write for Guest {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let stdin = self.process.stdin.as_mut().unwrap();
        if data == b"led.brightness\n"
            && let Some(left) = &mut self.change_on_read
        {
            *left -= 1;
            if *left == 0 {
                stdin.write_all(b"led.brightness 41\n")?;
                let mut reply = [0; 5];
                self.process
                    .stdout
                    .as_mut()
                    .unwrap()
                    .read_exact(&mut reply)?;
                assert_eq!(&reply, b"\r\n.\r\n");
            }
        }
        if self.lose_brightness && data == b"led.brightness 42\n" {
            stdin.write_all(b"ignored\n")?;
        } else {
            // Bound the QEMU semihosting FIFO independently of Focus replies.
            for part in data.chunks(64) {
                stdin.write_all(part)?;
                if part.len() == 64 && !part.ends_with(b"\n") {
                    let mut ack = [0];
                    self.process.stdout.as_mut().unwrap().read_exact(&mut ack)?;
                    assert_eq!(ack, [6]);
                }
            }
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.process.stdin.as_mut().unwrap().flush()
    }
}
impl Read for Guest {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.process.stdout.as_mut().unwrap().read(out)
    }
}
impl Link for Guest {
    fn timeout(&mut self, _: Duration) -> Result<()> {
        Ok(())
    }
    fn settle(&self) {}
    fn ensure_idle(&self) -> Result<()> {
        Ok(())
    }
}

#[test]
#[ignore = "requires the ARM Focus guest"]
fn verified_restore() -> Result<()> {
    let mut source = seed(Guest::start()?)?;
    focus::identify(&mut source, Profile::Embassy)?;
    let backup = snapshot(&mut source, ID, Profile::Embassy)?;
    source.change_on_read = Some(2);
    let drift = snapshot(&mut source, ID, Profile::Embassy).unwrap_err();
    assert!(drift.to_string().contains("led.brightness"));
    source.stop()?;
    let (_, expected) = validate(backup)?;
    for profile in [Profile::Stock, Profile::Embassy] {
        let mut guest = Guest::start()?;
        assert_eq!(restore_checked(&mut guest, profile, &expected, Ok)?, 0);
        guest.stop()?;
    }
    let mut guest = Guest::start()?;
    guest.lose_brightness = true;
    let error = restore_checked(&mut guest, Profile::Embassy, &expected, Ok).unwrap_err();
    assert!(error.to_string().contains("led.brightness"));
    guest.stop()?;
    if let Some(path) = std::env::var_os("DYGMA_BACKUP") {
        let (_, settings) = validate(serde_json::from_slice(&fs::read(path)?)?)?;
        for profile in [Profile::Stock, Profile::Embassy] {
            let mut guest = Guest::start()?;
            restore_checked(&mut guest, profile, &settings, Ok)?;
            guest.stop()?;
        }
    }
    Ok(())
}
