use crate::{APP, FLASH_SIZE, RELEASE_END_LIMIT, Result};
use std::{fs, path::Path};

pub const PAGE: usize = 4096;

pub(crate) fn resolve(mbr: u32, uicr: Option<u32>) -> Result<Option<usize>> {
    let base = match mbr {
        u32::MAX => uicr.unwrap_or(u32::MAX),
        _ => mbr,
    };
    if base == u32::MAX {
        return Ok(None);
    }
    let base = base as usize;
    if !(APP + 5 * PAGE..FLASH_SIZE).contains(&base) || !base.is_multiple_of(PAGE) {
        return Err("invalid bootloader address".into());
    }
    Ok(Some(base))
}

fn word(path: &Path) -> Result<u32> {
    let bytes = fs::read(path)?;
    let bytes = bytes
        .try_into()
        .map_err(|_| "expected exactly one four byte pointer")?;
    Ok(u32::from_le_bytes(bytes))
}

pub fn report(mbr: &Path, uicr: Option<&Path>) -> Result<usize> {
    let pointer = word(mbr)?;
    let base = resolve(pointer, uicr.map(word).transpose()?)?
        .ok_or("no configured bootloader pointer, check UICR.NRFFW[0]")?;
    let source = if pointer == u32::MAX { "UICR" } else { "MBR" };
    let storage = base - 5 * PAGE;
    let eeprom = base - 2 * PAGE;
    println!("{source} indicates bootloader at {base:#07x}");
    println!(
        "Tagged layout models FDS {storage:#07x}..{eeprom:#07x} and EEPROM {eeprom:#07x}..{base:#07x}"
    );
    println!(
        "Vendor sized erase to {RELEASE_END_LIMIT:#07x} extends {} pages beyond the storage boundary",
        RELEASE_END_LIMIT.saturating_sub(storage) / PAGE
    );
    println!("The unsized erase end and device behaviour are unknown.");
    Ok(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mbr_has_priority_and_erased_words_do_not_imply_a_layout() {
        assert_eq!(resolve(0x75000, Some(0x77000)).unwrap(), Some(0x75000));
        assert_eq!(resolve(u32::MAX, Some(0x77000)).unwrap(), Some(0x77000));
        assert_eq!(resolve(u32::MAX, Some(u32::MAX)).unwrap(), None);
        assert!(resolve(u32::MAX, Some(0x75001)).is_err());
        assert!(resolve(0, Some(0x77000)).is_err());
    }
}
