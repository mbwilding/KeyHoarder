//! Turns each `<vendor>/<model>/keyboard.toml` into a constant, so no_std crates and the
//! Configurator share one validated description.

use keyboard_manifest::{Loader, Manifest};
use std::{env, fmt::Write, fs, path::PathBuf};

fn directories(path: &PathBuf) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    found.sort();
    found
}

fn main() {
    println!("cargo::rerun-if-env-changed=GITHUB_RUN_NUMBER");
    let version = match env::var("GITHUB_RUN_NUMBER") {
        Ok(id) => {
            let run = id
                .parse::<std::num::NonZeroU64>()
                .expect("invalid GITHUB_RUN_NUMBER");
            assert_eq!(id, run.to_string(), "invalid GITHUB_RUN_NUMBER");
            format!(
                "{}.{}.{run}",
                env!("CARGO_PKG_VERSION_MAJOR"),
                env!("CARGO_PKG_VERSION_MINOR")
            )
        }
        Err(env::VarError::NotPresent) => env!("CARGO_PKG_VERSION").to_owned(),
        Err(e) => panic!("invalid GITHUB_RUN_NUMBER: {e}"),
    };
    println!("cargo::rustc-env=KEYHOARDER_VERSION={version}");
    println!("cargo::rerun-if-env-changed=KEYBOARD");
    let chosen = env::var("KEYBOARD")
        .expect("set KEYBOARD=<vendor>/<model>; .cargo/config.toml names the one host checks use");
    let examples = chosen.starts_with("example/");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(if examples {
        "../../fixtures/keyboards"
    } else {
        "../../keyboards"
    });
    let single = examples || env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("none");
    println!("cargo::rerun-if-changed={}", root.display());
    let mut out = String::new();
    let parts: Vec<u64> = version.split('.').map(|n| n.parse().unwrap()).collect();
    writeln!(out, "pub const VERSION_PARTS: [u64; 3] = {parts:?};").unwrap();
    let mut names = Vec::new();
    let mut selected = None;
    let mut wired = Vec::new();
    let mut preview = std::collections::BTreeMap::new();
    let mut artifacts = std::collections::BTreeSet::new();
    let mut published = std::collections::BTreeSet::new();
    for vendor in directories(&root) {
        for model in directories(&vendor) {
            if single && model != root.join(&chosen) {
                continue;
            }
            let path = model.join("keyboard.toml");
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            println!("cargo::rerun-if-changed={}", path.display());
            let m = Manifest::parse_with_layout(&text, |sibling| {
                let source = vendor.join(sibling).join("keyboard.toml");
                println!("cargo::rerun-if-changed={}", source.display());
                fs::read_to_string(source).ok()
            })
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let flags = text
                .lines()
                .map(str::trim)
                .skip_while(|s| *s != "[features]")
                .skip(1)
                .take_while(|s| !s.starts_with('['))
                .filter(|s| !s.starts_with('#'))
                .filter_map(|s| s.split_once('=').map(|(key, _)| key.trim()));
            assert!(
                flags.is_sorted(),
                "{} must list features alphabetically",
                path.display()
            );
            let place = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
            assert_eq!(
                (place(&vendor), place(&model)),
                (m.keyboard.vendor.clone(), m.keyboard.model.clone()),
                "{} must name its own directory",
                path.display()
            );
            for f in &m.firmware {
                let artifact = f.artifact();
                assert!(
                    artifacts.insert((f.controller.mcu().target(), artifact.to_owned())),
                    "duplicate firmware output {artifact} for {}",
                    f.controller.mcu().target()
                );
                if f.first_install.is_some() || f.controller.loader() == Loader::NiceNanoUf2 {
                    for name in std::iter::once(artifact).chain(f.scanner_artifact().as_deref()) {
                        assert!(
                            published.insert(name.to_ascii_lowercase()),
                            "duplicate web firmware output {name}"
                        );
                    }
                }
            }
            for action in m.preview.values() {
                if let Some(prior) = preview.insert(action.code, action.clone()) {
                    assert_eq!(
                        prior,
                        *action,
                        "conflicting preview code {:#x} in {}",
                        action.code,
                        path.display()
                    );
                }
            }
            let (width, height) = m.extent();
            let name = format!("{}_{}", m.keyboard.vendor, m.device_model())
                .to_uppercase()
                .replace('-', "_");
            writeln!(
                out,
                "pub const {name}: Keyboard = Keyboard {{ vendor: {:?}, brand: {:?}, model: {:?}, #[cfg(not(target_os = \"none\"))] directory: {:?}, name: {:?}, experimental: {}, display_name: {:?}, flash_instructions: {:?}, usb_vendor: {:#06x}, usb_product: {:#06x}, usb_manufacturer: {:?}, rows: {}, columns: {}, width: {:?}, mirrored: {}, height: {:?}, features: Features {{ animations: {}, audio: {}, battery: {}, battery_settings: {}, bluetooth: {}, caps_word: {}, chords: {}, lighting: {}, macros: {}, mouse: {}, multi: {}, rf: {}, split: {}, wireless: {} }}, firmware: &[{}], leds: {}, white: {}, palette: &{:?}, presets: {:?}, strips: &[{}], macros: &{:?}, multi_actions: &{:?}, layers: &[{}], keys: &[",
                m.keyboard.vendor,
                m.brand(),
                m.device_model(),
                m.keyboard.model,
                m.name(),
                m.keyboard.experimental,
                m.keyboard.display_name.as_deref().unwrap_or(&m.name()),
                m.keyboard.flash_instructions,
                m.usb.vendor_id,
                m.usb.product_id,
                m.usb.manufacturer,
                m.matrix.rows,
                m.matrix.columns,
                width,
                m.layout.mirror,
                height,
                m.features.lighting && m.features.animations,
                m.features.audio,
                m.features.battery,
                m.features.battery && m.features.battery_settings.unwrap_or(true),
                m.features.bluetooth,
                m.features.caps_word,
                m.features.chords,
                m.features.lighting,
                m.features.macros,
                m.features.mouse,
                m.features.multi,
                m.features.rf,
                m.features.split,
                m.features.rf || m.features.bluetooth,
                m.firmware
                    .iter()
                    .map(|f| format!(
                        "Firmware {{ board: {:?}, controller: Controller::{:?}, shield: {}, display: {}, display_mode: DisplayMode::{:?}, artifact: {:?}, first_install: {} }}",
                        f.board, f.controller, f.shield.map_or_else(|| "None".to_owned(), |s| format!("Some(Shield::{s:?})")),
                        f.display.map_or_else(|| "None".to_owned(), |d| format!("Some(Display::{d:?})")), f.display_mode.unwrap_or_default(), f.artifact(),
                        f.first_install.as_ref().map_or_else(|| "None".to_owned(), |i| format!(
                            "Some(FirstInstall {{ driver: InstallDriver::{:?}, scanner_artifact: {:?}, hardware: {:?}, loader_usb: {:?}, description: {:?} }})",
                            i.driver, f.scanner_artifact(), i.hardware, i.loader_usb, i.description
                        ))
                    ))
                    .collect::<Vec<_>>()
                    .join(", "),
                m.leds.count,
                m.leds.white,
                m.palette().unwrap(),
                m.leds.presets.unwrap_or([[255,0,0],[0,255,0],[0,0,255]]),
                m.leds
                    .strips
                    .iter()
                    .map(|s| format!(
                        "Strip {{ name: {:?}, first: {}, count: {}, segments: &{:?}, outline: &{:?}, bends: &{:?} }}",
                        s.name, s.first, s.count, s.segments, s.outline, s.bends
                    ))
                    .collect::<Vec<_>>()
                    .join(", "),
                m.macros,
                m.multi_actions(),
                (0..m.layers.len())
                    .map(|i| format!(
                        "Layer {{ while_held: {:?}, name: {:?}, keys: &{:?}, colors: &{:?} }}",
                        m.layers[i].while_held.map(|pair| pair.map(|n| n - 1)),
                        m.layers[i].name,
                        m.layer_keys(i).unwrap(),
                        m.layer_colors(i).unwrap()
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .unwrap();
            for k in &m.layout.keys {
                writeln!(
                    out,
                    "Key {{ row: {}, column: {}, x: {:?}, y: {:?}, w: {:?}, h: {:?}, r: {:?}, legend_angle: {:?}, led: {:?}, shape: &{:?} }},",
                    k.at[0],
                    k.at[1],
                    k.x,
                    k.y,
                    k.w,
                    k.h,
                    k.r,
                    m.legend_angle(k),
                    k.led,
                    m.outline(k)
                )
                .unwrap();
            }
            out.push_str("] };\n");
            if m.layout.keys[0].switch.is_some() {
                wired.push(name.clone());
                let mut keys = m.layout.keys.iter().collect::<Vec<_>>();
                keys.sort_by_key(|k| (k.led, k.at[1] >= m.matrix.columns / 2, k.at));
                let positions = keys.iter().map(|k| (k.at[0], k.at[1])).collect::<Vec<_>>();
                let switches = keys.iter().map(|k| k.switch.unwrap()).collect::<Vec<_>>();
                let rgb = keys.iter().map(|k| k.rgb).collect::<Option<Vec<_>>>();
                writeln!(
                    out,
                    "pub const {name}_WIRING: Wiring<{{ {name}.keys.len() }}> = Wiring {{ positions: {positions:?}, switches: {switches:?}, rgb: {rgb:?} }};"
                )
                .unwrap();
            }
            if model == root.join(&chosen) {
                selected = Some(name.clone());
            }
            names.push(name);
        }
    }
    names.sort();
    let board = selected.unwrap_or_else(|| {
        panic!("KEYBOARD={chosen} names no keyboards/<vendor>/<model>/keyboard.toml")
    });
    writeln!(
        out,
        "/// The keyboard this build is for: `KEYBOARD=<vendor>/<model>`.\npub const BOARD: Keyboard = {board};"
    )
    .unwrap();
    writeln!(
        out,
        "pub static ALL: &[Keyboard] = &[{}];",
        names.join(", ")
    )
    .unwrap();
    out.push_str("pub static PREVIEW: &[Special] = &[");
    for action in preview.values() {
        writeln!(
            out,
            "Special {{ code: {}, top: {:?}, label: {:?}, name: {:?} }},",
            action.code,
            action.top,
            action.label,
            format!("{} (preview only)", action.description)
        )
        .unwrap();
    }
    out.push_str("];\n");
    if wired.contains(&board) {
        writeln!(out, "pub use {board}_WIRING as BOARD_WIRING;").unwrap();
    }
    let target = PathBuf::from(env::var("OUT_DIR").unwrap()).join("keyboards.rs");
    fs::write(target, out).unwrap();
}
