use crate::{APP, FLASH_SIZE, LIMIT, RELEASE_END_LIMIT, Result};
use std::{fs, path::Path};

pub const PAGE: usize = 4096;
const JOURNAL_PAGES: usize = 3;

#[derive(Debug, PartialEq, Eq)]
struct Impact {
    gap: usize,
    fds: usize,
    eeprom: usize,
}

fn impact(base: usize, end: usize) -> Impact {
    let end = end.next_multiple_of(PAGE);
    let eeprom = base - 2 * PAGE;
    let fds = eeprom - 3 * PAGE;
    Impact {
        gap: LIMIT.min(fds).saturating_sub(end) / PAGE,
        fds: end.min(eeprom).saturating_sub(fds) / PAGE,
        eeprom: end.min(base).saturating_sub(eeprom) / PAGE,
    }
}

pub(crate) fn compare_updates(stock_end: usize, candidate_end: usize) {
    let ceiling = stock_end.max(candidate_end).next_multiple_of(PAGE);
    println!(
        "Model only. Stock and candidate require space through {ceiling:#07x} exclusive. The two page writer uses stock EEPROM. The comparison journal assumes {JOURNAL_PAGES} extra pages."
    );
    for base in [0x75000, 0x77000] {
        let narrow = impact(base, ceiling);
        let sized = impact(base, ceiling.max(RELEASE_END_LIMIT));
        println!(
            "Loader {base:#07x} with tagged storage. Erasing only the image pages leaves a gap of {} pages below {LIMIT:#07x}. The vendor sized erase leaves {} pages and overlaps {} FDS and {} EEPROM pages.",
            narrow.gap, sized.gap, sized.fds, sized.eeprom
        );
    }
    println!(
        "No pages allocated. Bootloader entry can erase settings independently. Installed unsized erase unknown."
    );
}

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
    fn neither_tagged_layout_preserves_a_journal_under_vendor_sized_erase() {
        for base in [0x75000, 0x77000] {
            assert_eq!(impact(base, 0x52758).gap, 24);
            assert_eq!(
                impact(base, LIMIT - JOURNAL_PAGES * PAGE).gap,
                JOURNAL_PAGES
            );
            assert_eq!(
                impact(base, LIMIT - JOURNAL_PAGES * PAGE + 1).gap,
                JOURNAL_PAGES - 1
            );
            assert_eq!(
                impact(base, RELEASE_END_LIMIT),
                Impact {
                    gap: 0,
                    fds: if base == 0x75000 { 2 } else { 0 },
                    eeprom: 0
                }
            );
        }
    }

    #[test]
    fn historical_full_erase_overlaps_all_five_storage_pages() {
        assert_eq!(
            impact(0x77000, 0x77000),
            Impact {
                gap: 0,
                fds: 3,
                eeprom: 2
            }
        );
        assert_eq!(impact(0x77000, 0x75001).eeprom, 1);
        assert_eq!(impact(0x77000, 0x75000).eeprom, 0);
    }

    #[test]
    fn mbr_has_priority_and_erased_words_do_not_imply_a_layout() {
        assert_eq!(resolve(0x75000, Some(0x77000)).unwrap(), Some(0x75000));
        assert_eq!(resolve(u32::MAX, Some(0x77000)).unwrap(), Some(0x77000));
        assert_eq!(resolve(u32::MAX, Some(u32::MAX)).unwrap(), None);
        assert!(resolve(u32::MAX, Some(0x75001)).is_err());
        assert!(resolve(0, Some(0x77000)).is_err());
    }
}
