//! Rasterise the shared SVG and embed the Windows icon and licences.

mod artwork;
#[path = "src/brand.rs"]
mod brand;
use artwork::{ICON, png};
use keyboards::udev;
use std::{collections::BTreeMap, fs, io, path::Path};

const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn draw(size: u32) -> Vec<u8> {
    let (w, h, _, pixels) = rune_svg::render_svg_rgba(ICON.as_bytes(), size, &Default::default())
        .expect("valid application icon");
    assert_eq!((w, h), (size, size));
    pixels
}

/// A 32 bit bitmap entry for an .ico: a BITMAPINFOHEADER of double height, BGRA rows bottom
/// first, then an empty AND mask.
fn dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    for v in [40u32, size, size * 2] {
        b.extend(v.to_le_bytes());
    }
    b.extend(1u16.to_le_bytes());
    b.extend(32u16.to_le_bytes());
    b.extend([0u8; 24]);
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            b.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    let mask_row = size.div_ceil(32) * 4;
    b.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
    b
}

fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut head = Vec::new();
    head.extend(
        [0u16, 1, images.len() as u16]
            .iter()
            .flat_map(|v| v.to_le_bytes()),
    );
    let mut offset = 6 + 16 * images.len() as u32;
    let mut body: Vec<u8> = Vec::new();
    for (size, data) in images {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        head.extend([dim, dim, 0, 0]);
        head.extend(1u16.to_le_bytes());
        head.extend(32u16.to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend(offset.to_le_bytes());
        offset += data.len() as u32;
        body.extend(data);
    }
    head.extend(body);
    head
}

fn scenes(out: &Path) {
    use std::fmt::Write;
    let mut source = String::from("macro_rules! scenes { ($($scene:expr,)*) => { &[$($scene,)*");
    for (i, board) in keyboards::ALL.iter().enumerate() {
        let mut add = |name: &str| {
            writeln!(
                source,
                "({name:?}, |s| s.connect_virtual(&keyboards::ALL[{i}])),"
            )
            .unwrap();
        };
        add(&format!("{}/{}", board.vendor, board.model));
        if keyboards::ALL
            .iter()
            .filter(|k| k.model == board.model)
            .count()
            == 1
        {
            add(board.model);
        }
    }
    source.push_str("] }; }");
    std::fs::write(out.join("scenes.rs"), source).unwrap();
}

fn translations(out: &Path) -> io::Result<()> {
    println!("cargo:rerun-if-changed=locales");
    println!("cargo:rerun-if-changed=src/brand.rs");
    let dir = out.join("locales");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(dir.join("app"))?;
    fs::copy("locales/locales.json", dir.join("locales.json"))?;
    for entry in fs::read_dir("locales/app")? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let mut messages: BTreeMap<String, String> = serde_json::from_slice(&fs::read(&path)?)?;
        for text in messages.values_mut() {
            *text = text
                .replace("{{app_name}}", brand::NAME)
                .replace("{{app_domain}}", brand::DOMAIN);
        }
        fs::write(
            dir.join("app").join(entry.file_name()),
            serde_json::to_vec(&messages)?,
        )?;
    }
    rune_i18n::codegen::generate_with(
        &dir,
        out,
        rune_i18n::codegen::Options::new().with_later(false),
    )
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(desktop)");
    if matches!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("linux" | "macos" | "windows")
    ) {
        println!("cargo::rustc-cfg=desktop");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.svg");
    println!("cargo:rerun-if-changed=artwork.rs");
    let out = std::env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    translations(out).expect("valid configurator translations");
    scenes(out);
    fs::write(
        out.join("70-keyhoarder.rules"),
        udev::rules().expect("valid udev rules"),
    )
    .unwrap();
    let images: Vec<(u32, Vec<u8>)> = SIZES.iter().map(|&s| (s, draw(s))).collect();
    std::fs::write(
        out.join("icon.png"),
        png(256, 256, &images.last().unwrap().1),
    )
    .unwrap();
    let entries: Vec<(u32, Vec<u8>)> = images
        .iter()
        .map(|(s, px)| {
            let data = if *s >= 256 {
                png(*s, *s, px)
            } else {
                dib(*s, px)
            };
            (*s, data)
        })
        .collect();
    let ico_path = out.join("icon.ico");
    std::fs::write(&ico_path, ico(&entries)).unwrap();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let rc = out.join("windows.rc");
        let filename = |path: &Path| path.display().to_string().replace('\\', "/");
        let mut resources = format!("1 ICON \"{}\"\n", filename(&ico_path));
        for (name, file) in [
            ("COPYING", "../../COPYING"),
            ("FONT_LICENCE", "assets/fonts/OFL.txt"),
            ("ICON_LICENCE", "assets/icons/README.md"),
        ] {
            println!("cargo:rerun-if-changed={file}");
            let path = std::path::absolute(file).unwrap();
            resources.push_str(&format!("{name} RCDATA \"{}\"\n", filename(&path)));
        }
        std::fs::write(&rc, resources).unwrap();
        embed_resource::compile(&rc, embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
