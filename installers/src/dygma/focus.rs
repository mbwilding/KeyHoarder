//! Stock Focus bridge for the scanner update and controller restart.
use super::{
    Backup,
    backup::{Settings, commands, values},
};
use crate::Target;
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
    Reading,
    Key,
    CheckingHalves,
    Writing(&'static str, usize, usize),
    Restart,
}

#[allow(async_fn_in_trait)]
pub trait Bridge {
    async fn request(&mut self, packet: &[u8], seconds: u8) -> Result<String, String>;
    async fn restart(&mut self) -> Option<String>;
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
    validate_scanner(scanner, false)
}

pub fn validate_scanner(scanner: &[u8], wired: bool) -> Result<(), String> {
    validate_image(scanner)?;
    let tag = dygma_half_loader::WIRED_SCANNER;
    if scanner.windows(tag.len()).any(|w| w == tag) != wired {
        return Err("Choose the matching scanner file for this Defy model.".into());
    }
    Ok(())
}

fn validate_image(scanner: &[u8]) -> Result<(), String> {
    if scanner.len() > dygma_half_loader::backup::SIZE
        || dygma_half_loader::Image::parse(scanner).is_err()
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
    let word = |at| u32::from_le_bytes(scanner[at..at + 4].try_into().unwrap());
    let expected = Seal {
        program: word(24),
        crc: word(20),
    };
    if before == expected {
        return link.expect("upgrade.keyscanner.finish", "true").await;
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

async fn read_setting(
    link: &mut impl Bridge,
    name: &str,
    count: usize,
) -> Result<Vec<u16>, String> {
    let parse = |raw: &str| {
        values(raw).map_err(|_| format!("Invalid USB reply for {name}. Reconnect and try again."))
    };
    let mut data = parse(&link.query(name).await?)?;
    if data.len() < count {
        data = parse(&link.query(name).await?)?;
    }
    if data.len() != count {
        return Err(format!(
            "Received {} of {count} expected values for {name}. Check the USB connection and retry.",
            data.len()
        ));
    }
    Ok(data)
}

async fn identify(link: &mut impl Bridge) -> Result<[u32; 2], String> {
    chip_id(&link.query("hardware.chip_id").await?)
        .ok_or_else(|| "Cannot identify the stock Neuron. Nothing was written.".into())
}

async fn capabilities(link: &mut impl Bridge, hardware: &str, name: &str) -> Result<bool, String> {
    if link.query("hardware.version").await? != hardware {
        return Err(format!("Select the serial port for {name}."));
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
    Ok(supports("upgrade.keyscanner.getWriteSize"))
}

pub(super) async fn inspect(
    link: &mut impl Bridge,
    target: Target,
) -> Result<([u32; 2], bool, Backup), String> {
    let size_query =
        capabilities(link, target.profile.hardware, target.keyboard.display_name).await?;
    let chip = identify(link).await?;
    link.progress(Step::Reading);
    let mut settings = Settings::new();
    for (name, count) in commands(target) {
        settings.insert(name, read_setting(link, name, count).await?);
    }
    let backup = Backup::from_settings(target, &settings)?;
    for (name, count) in commands(target) {
        if read_setting(link, name, count).await? != settings[name] {
            return Err(format!(
                "Two USB reads of {name} disagreed. Close other keyboard apps, reconnect and try again."
            ));
        }
    }
    if identify(link).await? != chip {
        return Err("The Neuron changed while reading settings. Nothing was written.".into());
    }
    Ok((chip, size_query, backup))
}

pub async fn prepare(link: &mut impl Bridge, target: Target, scanner: &[u8]) -> Result<(), String> {
    validate(scanner)?;
    link.progress(Step::Checking);
    let (chip, size_query, backup) = inspect(link, target).await?;
    link.remember(chip, &backup)?;
    program_halves(link, scanner, size_query).await
}

pub(super) async fn wired(
    link: &mut impl Bridge,
    scanner: &[u8],
) -> Result<Option<String>, String> {
    validate_scanner(scanner, true)?;
    let target = crate::targets()
        .find(|t| t.keyboard == &keyboards::DYGMA_DEFY_WIRED)
        .ok_or("Missing Wired Neuron installation profile.")?;
    link.progress(Step::Checking);
    let size_query =
        capabilities(link, target.profile.hardware, target.keyboard.display_name).await?;
    let id = link.query("hardware.chip_id").await?;
    if !id.bytes().all(|b| b.is_ascii_hexdigit())
        || chip_id(&id).is_none()
        || link.query("hardware.chip_id").await? != id
    {
        return Err("Cannot confirm the wired Neuron identity. Nothing was written.".into());
    }
    program_halves(link, scanner, size_query).await?;
    Ok(link.restart().await)
}

async fn program_halves(
    link: &mut impl Bridge,
    scanner: &[u8],
    size_query: bool,
) -> Result<(), String> {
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
