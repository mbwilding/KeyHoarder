use crate::Result;
use object::{
    LittleEndian as LE, Object, ObjectSection, elf,
    read::elf::{ElfFile32, ProgramHeader},
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fmt::Write, fs, ops::Range, path::Path};

const FLASH: Range<u32> = 0x0002_e000..0x0008_0000;
const RAM: Range<u32> = 0x2000_0000..0x2004_0000;
const PATH_MARKERS: [&str; 4] = ["crates/", "firmware/", "/home/", ".rs"];

fn sha256(data: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|w| *w == needle)
        .count()
}

/// The contiguous flash bytes from the lowest load address, as `objcopy -O binary` writes them.
pub fn flash_image(data: &[u8]) -> Result<Vec<u8>> {
    let file = ElfFile32::<LE>::parse(data)?;
    let mut loads = Vec::new();
    for header in file.elf_program_headers() {
        if header.p_type(LE) != elf::PT_LOAD {
            continue;
        }
        let bytes = header.data(LE, data).map_err(|_| "truncated segment")?;
        if !bytes.is_empty() {
            loads.push((header.p_paddr(LE), bytes));
        }
    }
    loads.sort_unstable_by_key(|&(addr, _)| addr);
    let start = loads.first().ok_or("no load")?.0;
    let mut image = Vec::new();
    for (addr, bytes) in loads {
        let offset = (addr - start) as usize;
        if offset < image.len() {
            return Err(format!("overlapping load at {addr:#x}").into());
        }
        image.resize(offset, 0);
        image.extend_from_slice(bytes);
    }
    Ok(image)
}

/// The application bytes the flasher writes: the flash image, padded by one erased word when it
/// ends on a page boundary, as `neuron_inspect::elf::inspect` does.
pub fn application_image(data: &[u8]) -> Result<Vec<u8>> {
    let mut image = flash_image(data)?;
    if image.len().is_multiple_of(4096) {
        image.extend_from_slice(&[0xff; 4]);
    }
    Ok(image)
}

pub fn measure(data: &[u8]) -> Result<BTreeMap<String, String>> {
    let file = ElfFile32::<LE>::parse(data)?;
    let mut loads = Vec::new();
    let mut ram: Option<Range<u32>> = None;
    for header in file.elf_program_headers() {
        if header.p_type(LE) != elf::PT_LOAD {
            continue;
        }
        let paddr = header.p_paddr(LE);
        let vaddr = header.p_vaddr(LE);
        let memsz = header.p_memsz(LE);
        let bytes = header.data(LE, data).map_err(|_| "truncated segment")?;
        if !bytes.is_empty() && FLASH.contains(&paddr) {
            loads.push((paddr, bytes));
        }
        if RAM.contains(&vaddr) && memsz != 0 {
            let end = vaddr + memsz;
            ram = Some(match ram {
                Some(r) => r.start.min(vaddr)..r.end.max(end),
                None => vaddr..end,
            });
        }
    }
    loads.sort_unstable_by_key(|&(addr, _)| addr);
    let start = loads.first().ok_or("no flash load")?.0;
    let mut image = Vec::new();
    for (addr, bytes) in &loads {
        if *addr as usize != start as usize + image.len() {
            return Err(format!("flash gap or overlap at {addr:#x}").into());
        }
        image.extend_from_slice(bytes);
    }
    let word = |i: usize| -> Result<u32> {
        let bytes = image.get(i * 4..i * 4 + 4).ok_or("missing vector table")?;
        Ok(u32::from_le_bytes(bytes.try_into()?))
    };
    let mut record = BTreeMap::new();
    let mut put = |key: &str, value: String| {
        record.insert(key.to_owned(), value);
    };
    put(
        "flash",
        format!("{start:#07x}..{:#07x}", start as usize + image.len()),
    );
    put("application.bytes", image.len().to_string());
    put("application.sha256", sha256(&image));
    put("sp", format!("{:#010x}", word(0)?));
    put("reset", format!("{:#010x}", word(1)?));
    if let Some(ram) = ram {
        put("ram", format!("{:#010x}..{:#010x}", ram.start, ram.end));
    }
    for name in [".text", ".rodata", ".data"] {
        let Some(section) = file.section_by_name(name) else {
            continue;
        };
        let bytes = section.data()?;
        put(&format!("{name}.bytes"), section.size().to_string());
        put(&format!("{name}.sha256"), sha256(bytes));
    }
    for marker in PATH_MARKERS {
        put(
            &format!("strings.{marker}"),
            count(&image, marker.as_bytes()).to_string(),
        );
    }
    Ok(record)
}

fn render(record: &BTreeMap<String, String>) -> String {
    record.iter().map(|(k, v)| format!("{k} {v}\n")).collect()
}

fn parse(text: &str) -> Result<BTreeMap<String, String>> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (key, value) = line.split_once(' ').ok_or("malformed record line")?;
            Ok((key.to_owned(), value.to_owned()))
        })
        .collect()
}

pub fn baseline(elf: &Path, out: &Path) -> Result<()> {
    let record = measure(&fs::read(elf)?)?;
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(out, render(&record))?;
    print!("{}", render(&record));
    println!("Recorded {}", out.display());
    Ok(())
}

pub fn compare(elf: &Path, baseline: &Path, exact: bool) -> Result<()> {
    let current = measure(&fs::read(elf)?)?;
    let expected = parse(&fs::read_to_string(baseline)?)?;
    let mut failed = Vec::new();
    let keys: std::collections::BTreeSet<_> = expected.keys().chain(current.keys()).collect();
    for key in keys {
        let (a, b) = (expected.get(key), current.get(key));
        if a == b {
            continue;
        }
        let required = exact || !(key.ends_with(".sha256") || key == "reset");
        println!(
            "{} {key}: {} -> {}",
            if required { "differs" } else { "moved" },
            a.map_or("absent", String::as_str),
            b.map_or("absent", String::as_str)
        );
        if required {
            failed.push(key.clone());
        }
    }
    if !failed.is_empty() {
        return Err(format!(
            "{} required fields differ from {}",
            failed.len(),
            baseline.display()
        )
        .into());
    }
    println!(
        "Ranges, sizes and stack pointer match {}.",
        baseline.display()
    );
    Ok(())
}
