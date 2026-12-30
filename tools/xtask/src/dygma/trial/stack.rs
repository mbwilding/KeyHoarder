use crate::{Result, harness::symbol};
use object::{Object, ObjectSection, ObjectSymbol};
use std::{fs, path::Path};

// Six or nine saved registers, SUB.W and an optional short SUB SP.
fn frame(code: &[u8]) -> Option<u32> {
    let words = code
        .first_chunk::<14>()?
        .as_chunks::<2>()
        .0
        .first_chunk::<7>()?;
    let [0xb5f0, 0xaf03, first, second, 0xf5ad, wide, small] = words.map(u16::from_le_bytes) else {
        return None;
    };
    let extra = match small {
        0xb080..=0xb0ff => u32::from(small & 127) * 4,
        0x4604 if (first, second, wide) == (0xf84d, 0xbd04, 0x5dee) => 0,
        _ => return None,
    };
    if wide & 0x8f00 != 0x0d00 {
        return None;
    }
    let rotate = 16 | u32::from((wide >> 11) & 14 | (wide >> 7) & 1);
    let bytes = u32::from(0x80 | wide & 0x7f).rotate_right(rotate);
    let saved = match (first, second) {
        (0xe92d, 0x0f00) => 36u32,
        (0xf84d, 0xbd04) => 24u32,
        _ => return None,
    };
    saved.checked_add(bytes)?.checked_add(extra)
}

// Settings load and the device menu run sequentially under the executor poll.
fn budget(main: u32, load: u32, devices: u32, available: u32) -> Result<()> {
    let used = main.saturating_add(load.max(devices));
    if available.saturating_sub(used) < 12 * 1024 {
        return Err(format!(
            "controller frames use {used} of {available} bytes, insufficient stack reserve"
        )
        .into());
    }
    println!(
        "Controller frames use {used} of {available} stack bytes. Main {main}, settings {load}, devices {devices}."
    );
    Ok(())
}

pub(super) fn check(path: &Path) -> Result<u32> {
    check_frames(path, false)
}

pub(super) fn check_dock_config(path: &Path) -> Result<u32> {
    check_frames(path, true)
}

fn check_frames(path: &Path, dock_config: bool) -> Result<u32> {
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
    // LLVM can inline the main future into the executor's poll function.
    let main_symbol = "_____embassy_main_task_inner_function0";
    let main = if elf.symbols().any(|s| {
        s.name()
            .is_ok_and(|n| n.starts_with("_RNCNvNv") && n.contains(main_symbol))
    }) {
        measure("_RNCNvNv", main_symbol)?
    } else {
        measure("_RNvMs", "_____embassy_main_task_inner_function0E4poll")?
    };
    let load = measure("_RNvNtNt", "dygma_neuron_wireless4nvmc5store4load")?;
    let load = if dock_config {
        load.saturating_add(measure("_RNvM", "6Neuron14load_bluetooth")?)
    } else {
        load
    };
    // The session runs inside the menu. LLVM can merge either into its caller.
    let mut devices = 0u32;
    for (prefix, name) in [
        ("_RNCNvNt", "dygma_neuron_wireless11radio_trial7devices0"),
        ("_RNCNvNt", "4peer5saved3run0"),
        ("_RNCNvNt", "4peer5saved7session0"),
    ] {
        if elf.symbols().any(|s| {
            s.name()
                .is_ok_and(|n| n.starts_with(prefix) && n.contains(name))
        }) {
            devices = devices.saturating_add(measure(prefix, name)?);
        }
    }
    if devices == 0 {
        return Err("missing Bluetooth session frame".into());
    }
    let top = symbol(path, "_stack_start")?;
    let floor = symbol(path, "__euninit")?;
    budget(
        main,
        load,
        devices,
        top.checked_sub(floor)
            .ok_or("invalid stack range")?
            .try_into()?,
    )?;
    Ok(main)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_counts_nested_settings_frames_but_excludes_the_later_menu() {
        let code = [0xb5f0, 0xaf03, 0xf84d, 0xbd04, 0xf5ad, 0x5dee, 0xb082].map(u16::to_le_bytes);
        let parent = frame(code.as_flattened()).unwrap();
        assert_eq!(parent, 7648);
        let mut reduced = code;
        reduced[6] = 0x4604u16.to_le_bytes();
        assert_eq!(frame(reduced.as_flattened()), Some(7640));
        reduced[6] = 0x4605u16.to_le_bytes();
        assert_eq!(frame(reduced.as_flattened()), None);
        assert!(budget(10808, 7560 + parent, 14192, 39108).is_ok());
        assert!(budget(10808, 7560 + parent, 14192, 38000).is_err());
    }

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
        assert!(budget(main, old, fixed, 40612).is_err());
        assert!(budget(main, fixed, old, 40612).is_err());
        assert!(budget(main, fixed, 15280, 40612).is_ok());
        assert_eq!(size(0, 0), None);
        assert_eq!(frame(&[]), None);
    }
}
