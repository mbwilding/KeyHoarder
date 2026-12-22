use crate::{Result, harness::symbol};
use object::{Object, ObjectSection, ObjectSymbol};
use std::{fs, path::Path};

// Nine saved registers, SUB.W with rotated immediate, then SUB SP in this Thumb build.
fn frame(code: &[u8]) -> Option<u32> {
    let words = code
        .first_chunk::<14>()?
        .as_chunks::<2>()
        .0
        .first_chunk::<7>()?;
    let [0xb5f0, 0xaf03, 0xe92d, 0x0f00, 0xf5ad, wide, small] = words.map(u16::from_le_bytes)
    else {
        return None;
    };
    if wide & 0x8f00 != 0x0d00 || small & 0xff80 != 0xb080 {
        return None;
    }
    let rotate = 16 | u32::from((wide >> 11) & 14 | (wide >> 7) & 1);
    let bytes = u32::from(0x80 | wide & 0x7f).rotate_right(rotate);
    36u32
        .checked_add(bytes)?
        .checked_add(u32::from(small & 127) * 4)
}

// Reserve another model and 4 KiB for other calls and interrupts. This checks two frames only.
fn budget(main: u32, load: u32, available: u32) -> Result<()> {
    let used = main.saturating_add(load);
    if available.saturating_sub(used) < 12 * 1024 {
        return Err(format!(
            "pairing settings frames use {used} of {available} bytes, insufficient stack reserve"
        )
        .into());
    }
    println!("Pairing settings frames use {used} of {available} stack bytes.");
    Ok(())
}

pub(super) fn check(path: &Path) -> Result<()> {
    let bytes = fs::read(path)?;
    let elf = object::File::parse(&*bytes)?;
    let text = elf.section_by_name(".text").ok_or("no application text")?;
    let measure = |prefix: &str, name: &str| -> Result<u32> {
        let mut symbols = elf.symbols().filter(|s| {
            s.name()
                .is_ok_and(|n| n.starts_with(prefix) && n.contains(name))
        });
        let s = symbols.next().ok_or_else(|| format!("missing {name}"))?;
        if symbols.next().is_some() {
            return Err(format!("ambiguous stack frame for {name}").into());
        }
        text.data_range(s.address() & !1, s.size())?
            .and_then(frame)
            .ok_or_else(|| format!("review changed Thumb prologue for {name}").into())
    };
    let main = measure("_RNCNvNv", "_____embassy_main_task_inner_function0")?;
    let load = measure("_RNvNtNt", "dygma_neuron_wireless4nvmc5store4load")?;
    let top = symbol(path, "_stack_start")?;
    let floor = symbol(path, "__euninit")?;
    budget(
        main,
        load,
        top.checked_sub(floor)
            .ok_or("invalid stack range")?
            .try_into()?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defy_pairing_rejects_the_extra_model_on_stack() {
        let size = |wide: u16, small: u16| {
            let code = [0xb5f0, 0xaf03, 0xe92d, 0x0f00, 0xf5ad, wide, small].map(u16::to_le_bytes);
            frame(code.as_flattened())
        };
        let main = size(0x5d1f, 0xb08f).unwrap();
        let old = size(0x4dcd, 0xb087).unwrap();
        let fixed = size(0x5d15, 0xb08f).unwrap();
        assert_eq!((main, old, fixed), (10272, 26304, 9632));
        assert!(budget(main, old, 40612).is_err());
        assert!(budget(main, fixed, 40612).is_ok());
        assert_eq!(size(0, 0), None);
        assert_eq!(frame(&[]), None);
    }
}
