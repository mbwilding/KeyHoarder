use super::{Link, Reply, Result, USAGE, exchange, transport};
use std::ffi::OsString;

const CODE: &str = "C00077000,00006f54,080f9450#";
const S140: &str = "C00001000,00025634,f49eac19#";
const POINTERS: [(u32, &str); 3] = [
    (0x75000, "C00000ff8,00000004,02b9676b#"),
    (0x77000, "C00000ff8,00000004,3af4218b#"),
    (u32::MAX, "C00000ff8,00000004,ffffffff#"),
];

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Evidence {
    pub historical: bool,
    pub pointer: Option<u32>,
}

impl Evidence {
    pub(super) fn matches_historical_layout(&self) -> bool {
        self.historical && self.pointer == Some(0x77000)
    }
}

pub(super) fn compare(port: &mut (impl Link + ?Sized)) -> Result<Evidence> {
    let historical = exchange(port, CODE, 2)? == Reply::Ack;
    let mut pointer = None;
    for (value, request) in POINTERS {
        if exchange(port, request, 2)? != Reply::Ack {
            continue;
        }
        if pointer.is_some() {
            return Err("Contradictory MBR replies. Identification stopped.".into());
        }
        pointer = Some(value);
    }
    Ok(Evidence {
        historical,
        pointer,
    })
}

pub(super) fn compare_s140(port: &mut (impl Link + ?Sized)) -> Result<()> {
    if exchange(port, S140, 2)? != Reply::Ack {
        return Err("S140 7.2.0 CRC was not confirmed.".into());
    }
    Ok(())
}

pub(super) fn port(args: &[OsString]) -> Result<Option<&str>> {
    let valid = |mode: &OsString| mode == "--identify-crc" || mode == "--identify-s140";
    match args {
        [mode] if valid(mode) => Ok(None),
        [mode, flag, path] if valid(mode) && flag == "--port" => {
            let name = path.to_str().ok_or(USAGE)?;
            if !name.is_empty() && !name.starts_with('-') {
                return Ok(Some(name));
            }
            Err(USAGE.into())
        }
        _ => Err(USAGE.into()),
    }
}

pub fn run(args: &[OsString]) -> Result<()> {
    let path = port(args)?;
    if args[0] == "--identify-s140" {
        let Some(path) = path else {
            println!("Offline S140 7.2.0 comparison. No device access.");
            println!("153140 bytes at 0x1000, CRC32 f49eac19. Excludes the MBR and RF host.");
            return Ok(());
        };
        let mut link = transport::open(path)?;
        compare_s140(link.as_mut())?;
        println!(
            "S140 7.2.0 CRC matched. This cannot authenticate the stack or authorise a flash."
        );
        return Ok(());
    }
    let Some(path) = path else {
        println!("Offline CRC identification preview. No device access.");
        println!("Historical N2 code at 0x77000, 28500 bytes, CRC32 080f9450.");
        println!("MBR word at 0xff8 compared with 0x75000, 0x77000 and erased.");
        return Ok(());
    };
    let mut link = transport::open(path)?;
    let evidence = compare(link.as_mut())?;
    drop(link);
    if evidence.historical {
        println!("Historical N2 code CRC matched at 0x77000.");
    } else {
        println!("Historical N2 code CRC was not confirmed.");
    }
    match evidence.pointer {
        Some(u32::MAX) => println!("MBR word matched the erased value. UICR was not checked."),
        Some(address) => println!("MBR bootloader word matched {address:#x}."),
        None => println!("No known MBR value was confirmed."),
    }
    println!("CRC comparisons cannot authenticate the running loader or authorise a flash.");
    if !evidence.matches_historical_layout() {
        return Err("Historical code and configured address were not jointly confirmed.".into());
    }
    Ok(())
}
