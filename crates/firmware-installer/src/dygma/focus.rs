//! Stock Focus bridge. Only the controller restart hands off to the N2 protocol.
use super::Backup;
use dygma_device::crc32;

pub const BLOCK: usize = 256;
pub const MAX_FRAME: usize = 16 * 1024;
const START: u32 = 0x5000;
const REQUIRED: &[&str] = &[
    "upgrade.start",
    "upgrade.neuron",
    "upgrade.keyscanner.isConnected",
    "upgrade.keyscanner.isBootloader",
    "upgrade.keyscanner.begin",
    "upgrade.keyscanner.getInfo",
    "upgrade.keyscanner.sendWrite",
    "upgrade.keyscanner.validate",
    "upgrade.keyscanner.finish",
];
const WRITE: &[u8] = b"upgrade.keyscanner.sendWrite ";
const END: &[u8] = b"\r\n.\r\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Checking,
    Key,
    CheckingHalves,
    Writing(&'static str, usize, usize),
    Restart,
}

#[allow(async_fn_in_trait)]
pub trait Bridge {
    async fn request(&mut self, packet: &[u8], seconds: u8) -> Result<String, String>;
    fn remember(&mut self, chip: [u32; 2], backup: &Backup) -> Result<(), String>;
    fn progress(&mut self, step: Step);
    fn milliseconds(&self) -> f64;
    async fn pause(&self);

    async fn query(&mut self, name: &str) -> Result<String, String> {
        self.request(format!("{name}\n").as_bytes(), 5).await
    }

    async fn expect(&mut self, name: &str, value: &str) -> Result<(), String> {
        if self.query(name).await? != value {
            return Err(format!(
                "Unexpected response to {name}. Installation stopped."
            ));
        }
        Ok(())
    }
}

pub fn frame(bytes: &[u8], multiline: bool) -> Result<Option<&str>, String> {
    if bytes.len() > MAX_FRAME {
        return Err("Oversized stock response.".into());
    }
    let Some(data) = bytes.strip_suffix(END) else {
        return Ok(None);
    };
    if data.windows(END.len()).any(|w| w == END)
        || !data.iter().all(|b| {
            b.is_ascii_graphic() || *b == b' ' || (multiline && matches!(b, b'\r' | b'\n'))
        })
    {
        return Err("Unexpected stock response.".into());
    }
    Ok(Some(std::str::from_utf8(data).unwrap().trim_end()))
}

pub fn validate(scanner: &[u8]) -> Result<(), String> {
    if scanner.len().next_multiple_of(4096) > 16384
        || defy_half_loader::Image::parse(scanner).is_err()
    {
        return Err("Invalid scanner package.".into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Side {
    id: u8,
    name: &'static str,
}

const SIDES: [Side; 2] = [
    Side {
        id: 0,
        name: "right",
    },
    Side {
        id: 1,
        name: "left",
    },
];

#[derive(Clone, Copy, PartialEq, Eq)]
struct Seal {
    program: u32,
    crc: u32,
}

fn seal(text: &str) -> Option<Seal> {
    let mut fields = text.split_ascii_whitespace();
    if fields.next()? != "1" || fields.next()?.parse::<u32>().ok()? != START {
        return None;
    }
    let program = fields.next()?.parse().ok()?;
    let crc = fields.next()?.parse().ok()?;
    if program == u32::MAX || crc == u32::MAX || fields.next()? != "true" || fields.next().is_some()
    {
        return None;
    }
    Some(Seal { program, crc })
}

async fn verify(link: &mut impl Bridge) -> Result<Seal, String> {
    let info = link.query("upgrade.keyscanner.getInfo").await?;
    let current = seal(&info).ok_or("Unexpected scanner hardware, address or program seal.")?;
    link.expect("upgrade.keyscanner.validate", "true").await?;
    Ok(current)
}

async fn select(link: &mut impl Bridge, side: Side, size_query: bool) -> Result<Seal, String> {
    link.expect(&format!("upgrade.keyscanner.begin {}", side.id), "true")
        .await?;
    if size_query {
        let size = link.query("upgrade.keyscanner.getWriteSize").await?;
        if !size
            .strip_suffix(" true")
            .and_then(|n| n.parse::<usize>().ok())
            .is_some_and(|n| n >= BLOCK)
        {
            return Err("Incompatible scanner transfer size.".into());
        }
    }
    verify(link).await
}

async fn write(
    link: &mut impl Bridge,
    side: Side,
    scanner: &[u8],
    size_query: bool,
    before: Seal,
) -> Result<(), String> {
    if select(link, side, size_query).await? != before {
        return Err("The scanner changed during preflight.".into());
    }
    let total = scanner.len() / BLOCK;
    for (i, block) in scanner.as_chunks::<BLOCK>().0.iter().enumerate() {
        link.progress(Step::Writing(side.name, i, total));
        let mut packet = Vec::with_capacity(WRITE.len() + BLOCK + 12);
        packet.extend(WRITE);
        packet.extend((START + (i * BLOCK) as u32).to_le_bytes());
        packet.extend((BLOCK as u32).to_le_bytes());
        packet.extend(block);
        packet.extend(crc32(block).to_le_bytes());
        if link.request(&packet, 6).await? != "true" {
            return Err(format!(
                "The {} scanner refused block {}.",
                side.name,
                i + 1
            ));
        }
    }
    let word = |at| u32::from_le_bytes(scanner[at..at + 4].try_into().unwrap());
    let expected = Seal {
        program: word(24),
        crc: word(20),
    };
    if verify(link).await? != expected {
        return Err("The new scanner program checksum does not match.".into());
    }
    link.expect("upgrade.keyscanner.finish", "true").await?;
    link.progress(Step::Writing(side.name, total, total));
    Ok(())
}

fn chip_id(text: &str) -> Option<[u32; 2]> {
    if !text.is_ascii() || text.len() != 16 {
        return None;
    }
    let word = |s: &str| {
        let digits = s.trim_start_matches(' ');
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok()
    };
    let id = [word(&text[8..])?, word(&text[..8])?];
    (!matches!(id, [0, 0] | [u32::MAX, u32::MAX])).then_some(id)
}

async fn check_setting(link: &mut impl Bridge, name: &str, saved: &[u16]) -> Result<(), String> {
    let parse = |raw: String| {
        raw.split_ascii_whitespace()
            .map(str::parse::<u16>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| format!("Invalid USB reply for {name}. Reconnect and try again."))
    };
    let first = parse(link.query(name).await?)?;
    if first == saved {
        return Ok(());
    }
    let expected = saved.len();
    let live = parse(link.query(name).await?)?;
    if first.len() >= expected && live != first {
        return Err(format!(
            "Two USB reads of {name} disagreed. Close other keyboard apps, reconnect and try again."
        ));
    }
    if live.len() != expected {
        return Err(format!(
            "Received {} of {expected} expected values for {name}. Check the USB connection and retry.",
            live.len()
        ));
    }
    let differences = live.iter().zip(saved).filter(|(a, b)| a != b).count();
    if differences == 0 {
        return Ok(());
    }
    let detail = if name == "keymap.custom" {
        format!("Keymap mismatch at {differences} of {expected} positions.")
    } else {
        format!("The backup differs at {name}.")
    };
    Err(format!(
        "{detail} Export a fresh backup, then close Bazecor."
    ))
}

pub(super) async fn inspect(
    link: &mut impl Bridge,
    backup: &Backup,
) -> Result<([u32; 2], bool), String> {
    if link.query("hardware.version").await? != backup.target.profile.hardware {
        return Err(format!(
            "Select the serial port for {}.",
            backup.target.keyboard.name
        ));
    }
    let help = link.query("help").await?;
    let supports = |command: &str| help.split_ascii_whitespace().any(|word| word == command);
    for &command in REQUIRED {
        if !supports(command) {
            return Err(format!(
                "The keyboard does not offer {command}. Nothing was written."
            ));
        }
    }
    let size_query = supports("upgrade.keyscanner.getWriteSize");
    let chip = chip_id(&link.query("hardware.chip_id").await?)
        .ok_or("Cannot identify the stock Neuron. Nothing was written.")?;
    for (name, saved) in &backup.checks {
        check_setting(link, name, saved).await?;
    }
    Ok((chip, size_query))
}

pub async fn prepare(
    link: &mut impl Bridge,
    backup: &Backup,
    scanner: &[u8],
) -> Result<(), String> {
    validate(scanner)?;
    link.progress(Step::Checking);
    let (chip, size_query) = inspect(link, backup).await?;
    link.remember(chip, backup)?;
    if !link.request(b"upgrade.start\n", 10).await?.is_empty() {
        return Err("Stock upgrade activation failed.".into());
    }
    for side in SIDES {
        link.expect(
            &format!("upgrade.keyscanner.isConnected {}", side.id),
            "true",
        )
        .await?;
        link.expect(
            &format!("upgrade.keyscanner.isBootloader {}", side.id),
            "false",
        )
        .await?;
    }
    if link.query("upgrade.isReady").await? != "false" {
        return Err(
            "No fresh confirmation available. Reconnect and wait for the key prompt.".into(),
        );
    }
    link.progress(Step::Key);
    let deadline = link.milliseconds() + 30_000.0;
    for _ in 0..100 {
        link.pause().await;
        if link.milliseconds() >= deadline {
            break;
        }
        match link.query("upgrade.isReady").await?.as_str() {
            "false" => continue,
            "true" if link.milliseconds() < deadline => {
                link.progress(Step::CheckingHalves);
                let mut checked = Vec::new();
                for side in SIDES {
                    checked.push((side, select(link, side, size_query).await?));
                    link.expect("upgrade.keyscanner.finish", "true").await?;
                }
                for (side, before) in checked {
                    write(link, side, scanner, size_query, before).await?;
                }
                link.progress(Step::Restart);
                return Ok(());
            }
            _ => break,
        }
    }
    Err("Confirmation expired. No firmware was written. Reconnect before trying again.".into())
}

#[cfg(test)]
mod tests;
