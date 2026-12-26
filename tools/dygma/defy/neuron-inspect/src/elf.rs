use crate::{APP, Result, check_vectors};
use object::{
    LittleEndian as LE, elf,
    read::elf::{FileHeader, ProgramHeader},
};
use std::ops::Range;

pub const LIMIT: usize = dygma_device::defy::memory::APP_LIMIT as usize;
const RAM: Range<usize> = 0x20009400..0x20020000;
const VECTORS: usize = 64 * 4;
// CLOCK_POWER, TWISPI1, RTC1, SPI2, USBD
const REQUIRED_IRQS: [usize; 5] = [16, 20, 33, 51, 55];

fn vectors(image: &[u8], entry: u32, code: &[Range<usize>]) -> Result<()> {
    check_vectors(image, APP, RAM.end as u32)?;
    let table = image
        .get(..VECTORS)
        .ok_or("incomplete nRF52833 vector table")?;
    let words = table.as_chunks::<4>().0;
    for (index, bytes) in words.iter().enumerate().skip(1) {
        let target = u32::from_le_bytes(*bytes);
        if index == 1 && target != entry {
            return Err("ELF entry differs from reset vector".into());
        }
        if target == 0
            && !matches!(index, 1..=6 | 11 | 12 | 14 | 15)
            && !REQUIRED_IRQS.contains(&index)
        {
            continue;
        }
        let addr = (target & !1) as usize;
        if target & 1 == 0
            || addr < APP + VECTORS
            || !code.iter().any(|r| r.contains(&addr) && addr + 2 <= r.end)
        {
            return Err(
                format!("vector {index} outside executable Thumb code: {target:#x}").into(),
            );
        }
    }
    for index in REQUIRED_IRQS {
        if let Some(other) = (1..words.len()).find(|&i| i != index && words[i] == words[index]) {
            return Err(
                format!("required vector {index} shares its handler with vector {other}").into(),
            );
        }
    }
    let reset = (entry & !1) as usize - APP;
    // The RF host calls Reset without loading MSP. Check cortex-m-rt's LDR and MSR.
    let Some(&[imm, 0x48, 0x80, 0xf3, 0x08, 0x88]) = image.get(reset..reset + 6) else {
        return Err("Reset does not restore MSP before using the stack".into());
    };
    let literal = ((reset + 4) & !3) + usize::from(imm) * 4;
    if !code
        .iter()
        .any(|r| r.contains(&(APP + reset)) && APP + reset + 6 <= r.end)
        || image.get(literal..literal + 4) != Some(&table[..4])
    {
        return Err("invalid Reset stack initialisation".into());
    }
    Ok(())
}

pub fn inspect(data: &[u8]) -> Result<Vec<u8>> {
    let header = elf::FileHeader32::<LE>::parse(data)?;
    if !header.is_little_endian()
        || header.e_type(LE) != elf::ET_EXEC
        || header.e_machine(LE) != elf::EM_ARM
        || header.e_version(LE) != 1
        || header.e_ehsize(LE) != 52
        || header.e_flags(LE) != elf::EF_ARM_EABI_VER5 | elf::EF_ARM_VFP_FLOAT
    {
        return Err("expected a little endian ARM EABI5 hard float executable".into());
    }
    let mut flash = Vec::new();
    let mut runtime: Vec<Range<usize>> = Vec::new();
    let mut code = Vec::new();
    for h in header.program_headers(LE, data)? {
        let size = h.p_filesz(LE) as usize;
        let mem = h.p_memsz(LE) as usize;
        let flags = h.p_flags(LE);
        match h.p_type(LE) {
            elf::PT_LOAD => {}
            elf::PT_GNU_STACK if size == 0 && mem == 0 && !flags.contains(elf::PF_X) => continue,
            other => return Err(format!("unexpected program header {other:#x}").into()),
        }
        let start = h.p_vaddr(LE) as usize;
        let load = h.p_paddr(LE) as usize;
        let end = start.checked_add(mem).ok_or("runtime overflow")?;
        let limit = load.checked_add(size).ok_or("load overflow")?;
        let align = h.p_align(LE) as usize;
        if mem == 0
            || size > mem
            || (align > 1
                && (!align.is_power_of_two() || start % align != h.p_offset(LE) as usize % align))
        {
            return Err(format!("invalid segment size or alignment at {start:#x}").into());
        }
        if runtime.iter().any(|r| start < r.end && r.start < end) {
            return Err(format!("runtime overlap at {start:#x}").into());
        }
        if RAM.contains(&start) && end <= RAM.end {
            if flags != elf::PF_R | elf::PF_W || (size == 0 && load != start) {
                return Err("unexpected RAM permissions or BSS load address".into());
            }
        } else if (APP..LIMIT).contains(&start) && end <= LIMIT {
            if load != start || mem != size || ![elf::PF_R, elf::PF_R | elf::PF_X].contains(&flags)
            {
                return Err("invalid flash mapping or permissions".into());
            }
            if flags.contains(elf::PF_X) {
                code.push(start..end);
            }
        } else {
            return Err(format!("reserved runtime range {start:#x}..{end:#x}").into());
        }
        runtime.push(start..end);
        if size != 0 {
            if load < APP || limit > LIMIT {
                return Err(format!("reserved flash load {load:#x}..{limit:#x}").into());
            }
            let bytes = h.data(LE, data).map_err(|_| "truncated segment")?;
            flash.push((load, bytes));
        }
        println!("LOAD {load:#010x} +{size:#x}   runtime {start:#010x}..{end:#010x}");
    }
    flash.sort_unstable_by_key(|&(addr, _)| addr);
    let mut image = Vec::new();
    for (addr, bytes) in flash {
        if addr != APP + image.len() {
            return Err(format!("flash gap or overlap at {addr:#x}").into());
        }
        image.extend_from_slice(bytes);
    }
    vectors(&image, header.e_entry(LE), &code)?;
    if image.len().is_multiple_of(4096) {
        // Historical N2 programmes one word past a page aligned image. An erased pad word moves
        // the end off the boundary so the requested erase covers that write.
        image.extend_from_slice(&[0xff; 4]);
        println!("Padded a page aligned image with one erased word");
    }
    let end = APP + image.len();
    if end > LIMIT {
        return Err("padded application would enter reserved flash".into());
    }
    let high = runtime.iter().map(|r| r.end).max().unwrap_or(0);
    if high <= RAM.start || high >= RAM.end {
        return Err("missing static RAM or no stack space".into());
    }
    println!(
        "Application {APP:#07x}..{end:#07x}, page ceiling {:#07x}, application limit {LIMIT:#07x}",
        end.next_multiple_of(4096)
    );
    println!(
        "{} bytes above static RAM before initial SP",
        RAM.end - high
    );
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLASH_HEADER: usize = 52;
    const DATA_HEADER: usize = 84;
    const BSS_HEADER: usize = 116;
    const OFFSET: usize = 148;
    const TEXT: usize = OFFSET + VECTORS;
    const LEN: usize = VECTORS + 24;

    fn word(data: &mut [u8], pos: usize, value: usize) {
        data[pos..pos + 4].copy_from_slice(&(value as u32).to_le_bytes());
    }

    fn executable() -> Vec<u8> {
        sized(LEN)
    }

    fn sized(len: usize) -> Vec<u8> {
        let mut data = vec![0; OFFSET + len + 4];
        data[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
        data[16..20].copy_from_slice(&[2, 0, 40, 0]);
        word(&mut data, 20, 1);
        word(&mut data, 24, APP + VECTORS + 1);
        word(&mut data, 28, FLASH_HEADER);
        word(&mut data, 36, 0x05000400);
        data[40..46].copy_from_slice(&[52, 0, 32, 0, 3, 0]);
        for (pos, fields) in [
            (FLASH_HEADER, [1, OFFSET, APP, APP, len, len, 5, 4]),
            (
                DATA_HEADER,
                [1, OFFSET + len, RAM.start, APP + len, 4, 4, 6, 4],
            ),
            (
                BSS_HEADER,
                [
                    1,
                    OFFSET + len + 4,
                    RAM.start + 4,
                    RAM.start + 4,
                    0,
                    32,
                    6,
                    4,
                ],
            ),
        ] {
            for (i, field) in fields.into_iter().enumerate() {
                word(&mut data, pos + 4 * i, field);
            }
        }
        word(&mut data, OFFSET, RAM.end);
        word(&mut data, OFFSET + 4, APP + VECTORS + 1);
        word(&mut data, OFFSET + 8, APP + VECTORS + 23);
        for i in 3..64 {
            word(&mut data, OFFSET + i * 4, APP + VECTORS + 7);
        }
        for (i, vector) in REQUIRED_IRQS.into_iter().enumerate() {
            word(&mut data, OFFSET + vector * 4, APP + VECTORS + 13 + 2 * i);
        }
        data[TEXT..TEXT + 6].copy_from_slice(&[1, 0x48, 0x80, 0xf3, 8, 0x88]);
        word(&mut data, TEXT + 8, RAM.end);
        word(&mut data, OFFSET + len, 0x12345678);
        data
    }

    #[test]
    fn pads_a_page_aligned_image_with_one_erased_word() {
        let data = sized(4092);
        let image = inspect(&data).unwrap();
        assert_eq!(image.len(), 4100);
        assert_eq!(image[..4096], data[OFFSET..OFFSET + 4096]);
        assert_eq!(image[4096..], [0xff; 4]);
    }

    #[test]
    fn includes_ram_initialisers_but_excludes_zero_fill() {
        let data = executable();
        assert_eq!(inspect(&data).unwrap(), data[OFFSET..]);
        assert!(inspect(&data[..data.len() - 1]).is_err());
        assert!(inspect(&data[..40]).is_err());
    }

    fn reject(cases: &[(usize, usize)]) {
        for &(pos, value) in cases {
            let mut data = executable();
            word(&mut data, pos, value);
            assert!(inspect(&data).is_err(), "accepted {pos:#x} = {value:#x}");
        }
    }

    #[test]
    fn rejects_reserved_loads_gaps_overlap_and_overflow() {
        reject(&[
            (FLASH_HEADER + 8, APP - 4),
            (FLASH_HEADER + 12, APP - 4),
            (DATA_HEADER + 12, LIMIT - 2),
            (DATA_HEADER + 12, 0x10001000),
            (DATA_HEADER + 12, APP + LEN + 4),
            (DATA_HEADER + 12, APP + LEN - 4),
            (DATA_HEADER + 12, 0xfffffffe),
            (DATA_HEADER + 8, RAM.start - 4),
            (DATA_HEADER + 8, RAM.start + 4),
            (BSS_HEADER + 20, 0xffffffff),
            (DATA_HEADER + 16, 8),
            (DATA_HEADER + 4, 0xfffffffc),
            (BSS_HEADER + 12, 0),
            (FLASH_HEADER + 24, 7),
        ]);
    }

    #[test]
    fn requires_dedicated_handlers_for_clock_spi_timer_and_usb() {
        for vector in [16, 20, 33, 51, 55] {
            let pos = OFFSET + vector * 4;
            reject(&[
                (pos, 0),
                (pos, APP + VECTORS + 1),
                (pos, APP + VECTORS + 7),
                (pos, APP + VECTORS + 23),
                (pos, APP + LEN + 1),
            ]);
        }
        reject(&[(OFFSET + 51 * 4, APP + VECTORS + 15)]);
    }

    #[test]
    fn rejects_wrong_abi_vectors_and_missing_stack_switch() {
        reject(&[
            (16, 0),
            (36, 0),
            (24, APP + VECTORS + 3),
            (OFFSET, RAM.start),
            (OFFSET + 4, APP + VECTORS),
            (FLASH_HEADER + 24, 4),
            (TEXT, 0xff52f002),
            (TEXT + 8, RAM.start),
        ]);
    }
}
