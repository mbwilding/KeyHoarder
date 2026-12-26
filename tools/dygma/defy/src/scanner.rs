use firmware_tools::{Result, stack_sizes};
use object::{
    LittleEndian, Object, ObjectSection,
    elf::{EM_ARM, ET_EXEC, PT_LOAD, SHT_PROGBITS},
    read::elf::{ElfFile32, FileHeader, ProgramHeader, SectionHeader},
};
use settings_store::crc32;

pub const VERSION: u32 = 0x10000;
const CODE: u32 = 0x10006200;
const STACK: u32 = 16384;

pub struct Layout<'a> {
    pub code: &'a [u8],
    pub entry: u32,
    pub bss: u32,
    pub metadata: Option<&'a [u8]>,
}

fn validate_vectors(bytes: &[u8], entry: u32, end: u32) -> Result<()> {
    if bytes.len() != 204 {
        return Err("invalid inspection size".into());
    }
    let word = |i: usize| u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap());
    if word(0) != 0x20040000 || word(1) != entry {
        return Err("invalid reset vectors".into());
    }
    let targets = [entry, word(2), word(48), word(49), word(50)];
    for (i, &address) in targets.iter().enumerate() {
        if address & 1 == 0
            || !(CODE..end).contains(&(address & !1))
            || targets[..i].contains(&address)
        {
            return Err("invalid or aliased inspection targets".into());
        }
    }
    for i in 2..48 {
        let expected = if matches!(i, 4..=10 | 12 | 13) {
            0
        } else {
            word(2)
        };
        if word(i) != expected {
            return Err(format!("invalid vector {i}").into());
        }
    }
    Ok(())
}

pub fn inspect(elf: &[u8]) -> Result<Layout<'_>> {
    let file = ElfFile32::<LittleEndian>::parse(elf)?;
    let le = LittleEndian;
    let header = file.elf_header();
    if header.e_machine(le) != EM_ARM
        || header.e_type(le) != ET_EXEC
        || (
            header.e_phentsize(le),
            header.e_phnum(le),
            header.e_shentsize(le),
        ) != (32, 3, 40)
    {
        return Err("expected a little endian ELF32 ARM scanner executable".into());
    }
    let entry = header.e_entry(le);
    let segments = file.elf_program_headers();
    let regions = [
        (CODE, 0x1003aee4, 5),
        (0x200000c0, 0x2003c000, 6),
        (0x2003c000, 0x20040000, 6),
    ];
    for (i, (start, end, flags)) in regions.into_iter().enumerate() {
        let s = &segments[i];
        let len = s.p_memsz(le);
        if s.p_type(le) != PT_LOAD
            || s.p_flags(le).0 != flags
            || s.p_vaddr(le) != start
            || s.p_paddr(le) != start
            || !(1..=end - start).contains(&len)
            || s.p_filesz(le) != if i == 0 { len } else { 0 }
        {
            return Err(format!("invalid segment {i} or memory budget exceeded").into());
        }
    }
    let first = &segments[0];
    let code = first.data(le, elf).map_err(|_| "truncated scanner code")?;
    let start = u64::from(first.p_offset(le));
    let end = CODE + first.p_memsz(le);
    if entry & 1 == 0 || !(CODE..end).contains(&(entry & !1)) || segments[2].p_memsz(le) != STACK {
        return Err("invalid scanner entry or stack reservation".into());
    }
    let mut metadata = None;
    let mut frames = Vec::new();
    for section in file.sections() {
        match section.name_bytes()? {
            b".inspection" => {
                let h = section.elf_section_header();
                let (pos, len) = section.file_range().ok_or("missing inspection data")?;
                if metadata.is_some()
                    || h.sh_type(le) != SHT_PROGBITS
                    || h.sh_flags(le).0 != 0
                    || h.sh_addr(le) != 0
                    || (pos < start + code.len() as u64 && pos + len > start)
                {
                    return Err("invalid or duplicate inspection section".into());
                }
                let bytes = section.data()?;
                validate_vectors(bytes, entry, end)?;
                metadata = Some(bytes);
            }
            b".stack_sizes" => frames.extend(stack_sizes(section.data()?)?),
            _ => (),
        }
    }
    let total: u64 = frames.iter().map(|&n| u64::from(n)).sum();
    if frames.is_empty() || total >= u64::from(STACK) {
        return Err("missing or excessive stack records".into());
    }
    Ok(Layout {
        code,
        entry,
        bss: segments[1].p_memsz(le),
        metadata,
    })
}

impl Layout<'_> {
    pub fn budget(&self, limit: usize) -> Result<usize> {
        let size = (4608 + self.code.len()).next_multiple_of(256);
        if self.metadata.is_some() || size > limit {
            return Err("expected an unsealed measurement within the scanner budget".into());
        }
        println!(
            "{} bytes code, {} bytes BSS, {STACK} reserved stack, {size} bytes in {} pages",
            self.code.len(),
            self.bss,
            size.div_ceil(4096)
        );
        Ok(size)
    }

    pub fn build(&self, current: u8, strip: u8) -> Result<Vec<u8>> {
        let metadata = self.metadata.ok_or("missing inspection section")?;
        let len = 512 + self.code.len();
        let mut image = vec![0; 4096 + len.next_multiple_of(256)];
        image[4352..4544].copy_from_slice(&metadata[..192]);
        image[4544..4546].copy_from_slice(&[current, strip]);
        image[4608..4096 + len].copy_from_slice(self.code);
        let checksum = crc32(&image[4096..4096 + len]);
        for (dst, word) in image[..28]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip([1u32, 28, 0, 0x6000, len as u32, checksum, VERSION])
        {
            dst.copy_from_slice(&word.to_le_bytes());
        }
        let seal = crc32(&image[..28]);
        image[8..12].copy_from_slice(&seal.to_le_bytes());
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_truncated_elf() {
        assert!(inspect(b"\x7fELF\x01\x01").is_err());
    }
}
