use crate::Result;
use object::{Object, ObjectSection, ObjectSymbol, SymbolKind};
use std::{collections::BTreeMap, fs, path::Path};

/// Demangles legacy Rust symbols to a path without the trailing hash, so a crate rename or move does not change the key.
pub fn normalise(raw: &str, renames: &[(String, String)]) -> String {
    if raw.starts_with("_R") {
        return v0(raw, renames);
    }
    let Some(mut rest) = raw.strip_prefix("_ZN") else {
        return raw.to_owned();
    };
    let mut parts = Vec::new();
    while let Some(end) = rest.find(|c: char| !c.is_ascii_digit()) {
        if end == 0 {
            break;
        }
        let Ok(len) = rest[..end].parse::<usize>() else {
            break;
        };
        let Some(part) = rest.get(end..end + len) else {
            break;
        };
        parts.push(part.to_owned());
        rest = &rest[end + len..];
    }
    if parts.last().is_some_and(|p| {
        p.len() == 17 && p.starts_with('h') && p[1..].bytes().all(|b| b.is_ascii_hexdigit())
    }) {
        parts.pop();
    }
    let mut name = parts.join("::");
    for (old, new) in renames {
        name = name.replace(old.as_str(), new);
    }
    name
}

/// Drops crate disambiguators and back reference offsets, which change with crate names and hash lengths.
fn v0(raw: &str, renames: &[(String, String)]) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        let tag = bytes[i];
        let skip = |from: usize| {
            let mut j = from;
            while j < bytes.len() && bytes[j].is_ascii_alphanumeric() {
                j += 1;
            }
            (j < bytes.len() && bytes[j] == b'_').then_some(j + 1)
        };
        if matches!(tag, b'C' | b'M' | b'X' | b'Y')
            && bytes.get(i + 1) == Some(&b's')
            && let Some(next) = skip(i + 2)
        {
            out.push(tag as char);
            i = next;
            continue;
        }
        if tag == b'B'
            && i > 1
            && let Some(next) = skip(i + 1)
        {
            out.push_str("B_");
            i = next;
            continue;
        }
        out.push(tag as char);
        i += 1;
    }
    for (old, new) in renames {
        if old.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_') {
            out = out.replace(
                &format!("{}{old}", old.len()),
                &format!("{}{new}", new.len()),
            );
        } else {
            out = out.replace(old.as_str(), new);
        }
    }
    out
}

/// Crate renames and module moves since the function baseline, as `old<TAB>new` lines.
/// Entries without digits are identifiers and match with their v0 length prefix. Others replace raw text.
pub fn renames(table: &Path) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for line in fs::read_to_string(table)?.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let (old, new) = line.split_once('\t').ok_or("expected old<TAB>new")?;
        out.push((old.to_owned(), new.to_owned()));
    }
    Ok(out)
}

const FLASH: std::ops::Range<u32> = 0x0002_e000..0x0008_0000;
const RAM: std::ops::Range<u32> = 0x2000_0000..0x2004_0000;

/// Masks Thumb branch and call offsets and literal words that hold flash or RAM addresses, which move with layout.
fn masked(bytes: &[u8], start: u32, marks: &[(u32, bool)]) -> Vec<u8> {
    let data_at = |addr: u32| {
        marks
            .iter()
            .rev()
            .find(|(at, _)| *at <= addr)
            .is_some_and(|(_, data)| *data)
    };
    let mut out = bytes.to_vec();
    let mut i = 0;
    while i + 1 < out.len() {
        let addr = start + i as u32;
        if data_at(addr) {
            if addr.is_multiple_of(4) && i + 4 <= out.len() {
                let word = u32::from_le_bytes(out[i..i + 4].try_into().unwrap());
                if FLASH.contains(&(word & !1)) || RAM.contains(&word) {
                    out[i..i + 4].fill(0);
                }
                i += 4;
            } else {
                i += 2;
            }
            continue;
        }
        let first = u16::from_le_bytes([out[i], out[i + 1]]);
        if i + 7 < out.len()
            && let Some(value) = address_pair(&out[i..i + 8])
            && (FLASH.contains(&(value & !1)) || RAM.contains(&value))
        {
            for at in [i, i + 4] {
                let hw1 = u16::from_le_bytes([out[at], out[at + 1]]) & 0xfbf0;
                let hw2 = u16::from_le_bytes([out[at + 2], out[at + 3]]) & 0x0f00;
                out[at..at + 2].copy_from_slice(&hw1.to_le_bytes());
                out[at + 2..at + 4].copy_from_slice(&hw2.to_le_bytes());
            }
            i += 8;
            continue;
        }
        if first >> 11 >= 0b11101 && i + 3 < out.len() {
            let second = u16::from_le_bytes([out[i + 2], out[i + 3]]);
            if first >> 11 == 0b11110 && second >> 15 == 1 && (second >> 12) & 0b101 != 0 {
                out[i..i + 2].copy_from_slice(&(first & 0xf800).to_le_bytes());
                out[i + 2..i + 4].copy_from_slice(&(second & 0xd000).to_le_bytes());
            }
            i += 4;
        } else {
            i += 2;
        }
    }
    out
}

/// Decodes an adjacent MOVW and MOVT to the same register, the usual way to load a 32 bit address.
fn address_pair(bytes: &[u8]) -> Option<u32> {
    let hw = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let imm = |a: u16, b: u16| {
        (u32::from(a & 0xf) << 12)
            | (u32::from((a >> 10) & 1) << 11)
            | (u32::from((b >> 12) & 7) << 8)
            | u32::from(b & 0xff)
    };
    let (w1, w2, t1, t2) = (hw(0), hw(2), hw(4), hw(6));
    if w1 & 0xfbf0 != 0xf240
        || t1 & 0xfbf0 != 0xf2c0
        || w2 & 0x8f00 != t2 & 0x8f00
        || w2 & 0x8000 != 0
    {
        return None;
    }
    Some(imm(t1, t2) << 16 | imm(w1, w2))
}

type Bodies = BTreeMap<String, Vec<(u64, Vec<u8>)>>;

fn bodies(path: &Path, renames: &[(String, String)]) -> Result<Bodies> {
    let data = fs::read(path)?;
    let file = object::File::parse(&*data)?;
    let mut marks: Vec<(u32, bool)> = file
        .symbols()
        .filter_map(|s| match s.name().ok()? {
            n if n == "$t" || n.starts_with("$t.") => Some((s.address() as u32, false)),
            n if n == "$d" || n.starts_with("$d.") => Some((s.address() as u32, true)),
            _ => None,
        })
        .collect();
    marks.sort_unstable();
    let mut out: Bodies = BTreeMap::new();
    for symbol in file.symbols() {
        if symbol.kind() != SymbolKind::Text || symbol.size() == 0 {
            continue;
        }
        let section =
            file.section_by_index(symbol.section_index().ok_or("symbol without section")?)?;
        let start = (symbol.address() & !1) as u32;
        let offset = (start as u64 - section.address()) as usize;
        let bytes = section
            .data()?
            .get(offset..offset + symbol.size() as usize)
            .ok_or("symbol outside section")?;
        out.entry(normalise(symbol.name()?, renames))
            .or_default()
            .push((symbol.size(), masked(bytes, start, &marks)));
    }
    for entries in out.values_mut() {
        entries.sort();
    }
    Ok(out)
}

pub fn compare(base: &Path, new: &Path, renames: &[(String, String)]) -> Result<()> {
    let before = bodies(base, renames)?;
    let after = bodies(new, &[])?;
    let mut differ = 0;
    let mut bytes = 0;
    for (name, entries) in &before {
        match after.get(name) {
            Some(other) if other == entries => {}
            Some(other) if other.iter().map(|e| e.0).eq(entries.iter().map(|e| e.0)) => {
                bytes += 1;
                println!("bytes {name}");
                for ((_, a), (_, b)) in entries.iter().zip(other) {
                    let offsets: Vec<String> = (0..a.len())
                        .step_by(2)
                        .filter(|&i| a[i..i + 2] != b[i..i + 2])
                        .take(8)
                        .map(|i| {
                            format!(
                                "+{i:#x} {:02x}{:02x}->{:02x}{:02x}",
                                a[i + 1],
                                a[i],
                                b[i + 1],
                                b[i]
                            )
                        })
                        .collect();
                    println!("  {}", offsets.join(" "));
                }
            }
            Some(other) => {
                differ += 1;
                let a: Vec<_> = entries.iter().map(|e| e.0).collect();
                let b: Vec<_> = other.iter().map(|e| e.0).collect();
                println!("size {name}: {a:?} -> {b:?}");
            }
            None => {
                differ += 1;
                println!("removed {name}");
            }
        }
    }
    for name in after.keys().filter(|n| !before.contains_key(*n)) {
        differ += 1;
        println!("added {name}");
    }
    let count: usize = before.values().map(Vec::len).sum();
    if differ != 0 || bytes != 0 {
        return Err(format!(
            "{differ} names differ in presence or size and {bytes} in masked bytes, of {} names",
            before.len()
        )
        .into());
    }
    println!(
        "All {count} functions under {} names match in size and in bytes apart from branch offsets and address literals.",
        before.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_hash_and_applies_renames() {
        let renames = [("defy_protocol".to_owned(), "dygma_protocol".to_owned())];
        assert_eq!(
            normalise(
                "_ZN13defy_protocol3spi4Link4poll17h0123456789abcdefE",
                &renames
            ),
            "dygma_protocol::spi::Link::poll"
        );
        assert_eq!(normalise("memcpy", &renames), "memcpy");
        assert_eq!(
            normalise("_RNvNtCsabc123_13defy_protocol3spi4pollB6_", &renames),
            normalise("_RNvNtCsZZ_14dygma_protocol3spi4pollB9_", &[])
        );
        assert_eq!(
            normalise("_ZN4core3fmt5write17hffffffffffffffffE", &[]),
            "core::fmt::write"
        );
    }

    #[test]
    fn masks_calls_and_address_literals_only() {
        let code = [
            0x00, 0xf0, 0x10, 0xf8, 0x01, 0x20, 0x00, 0xbf, 0x01, 0xe1, 0x02, 0x00, 0x05, 0x00,
            0x00, 0x00,
        ];
        let out = masked(&code, 0x2e100, &[(0x2e100, false), (0x2e108, true)]);
        assert_eq!(
            out,
            [
                0x00, 0xf0, 0x00, 0xd0, 0x01, 0x20, 0x00, 0xbf, 0, 0, 0, 0, 0x05, 0, 0, 0
            ]
        );
    }

    #[test]
    fn masks_movw_movt_address_pairs() {
        let pair = [0x4f, 0xf6, 0x1d, 0x00, 0xc0, 0xf2, 0x02, 0x00];
        assert_eq!(address_pair(&pair), Some(0x0002_f81d));
        let moved = [0x4f, 0xf6, 0x2d, 0x00, 0xc0, 0xf2, 0x02, 0x00];
        assert_eq!(masked(&pair, 0x2e000, &[]), masked(&moved, 0x2e000, &[]));
        let constant = [0x43, 0xf2, 0xef, 0x50, 0xc0, 0xf2, 0x00, 0x00];
        assert_eq!(address_pair(&constant), Some(0x35ef));
        assert_eq!(masked(&constant, 0x2e000, &[]), constant);
    }
}
