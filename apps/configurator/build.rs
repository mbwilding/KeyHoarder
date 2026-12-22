//! Draws the application icon into an .ico for the Windows executable and a PNG for the window
//! icon elsewhere. Keep it in step with `assets/icon.svg` and `ui::components::nav::logo`.

use std::path::Path;

const BOX: f32 = 64.0;
const PINK: [f32; 3] = [254.0 / 255.0, 0.0, 124.0 / 255.0];
const VIOLET: [f32; 3] = [107.0 / 255.0, 20.0 / 255.0, 249.0 / 255.0];
const WHITE: [f32; 3] = [1.0; 3];
const SLIDERS: [(f32, f32); 2] = [(23.0, 37.0), (35.0, 27.0)];
const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// Signed distance from `p` to a rounded box centred on `c` with half size `h`.
fn rounded(p: [f32; 2], c: [f32; 2], h: [f32; 2], r: f32) -> f32 {
    let q = [
        (p[0] - c[0]).abs() - h[0] + r,
        (p[1] - c[1]).abs() - h[1] + r,
    ];
    let outside = (q[0].max(0.0).powi(2) + q[1].max(0.0).powi(2)).sqrt();
    outside + q[0].max(q[1]).min(0.0) - r
}

fn over(dst: [f32; 3], c: [f32; 3], a: f32) -> [f32; 3] {
    std::array::from_fn(|i| dst[i] + (c[i] - dst[i]) * a)
}

/// The icon at one point of its 64 point box.
fn shade(p: [f32; 2]) -> [f32; 4] {
    if rounded(p, [32.0, 32.0], [26.0, 26.0], 13.0) > 0.0 {
        return [0.0; 4];
    }
    let t = ((p[1] - 6.0) / 52.0).clamp(0.0, 1.0);
    let mut px = over(PINK, VIOLET, t);
    if rounded(p, [32.0, 29.0], [20.0, 20.0], 9.0) <= 0.0 {
        px = over(px, WHITE, 0.18);
    }
    for (y, _) in SLIDERS {
        if rounded(p, [32.0, y], [12.75, 1.75], 1.75) <= 0.0 {
            px = over(px, WHITE, 0.75);
        }
    }
    for (y, x) in SLIDERS {
        if rounded(p, [x, y], [5.25, 5.25], 5.25) <= 0.0 {
            px = WHITE;
        }
    }
    [px[0], px[1], px[2], 1.0]
}

/// The icon at `size` pixels square as RGBA rows, top first.
fn draw(size: u32) -> Vec<u8> {
    const SS: u32 = 4;
    let scale = BOX / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let s = shade([
                        (x as f32 + (sx as f32 + 0.5) / SS as f32) * scale,
                        (y as f32 + (sy as f32 + 0.5) / SS as f32) * scale,
                    ]);
                    for i in 0..3 {
                        acc[i] += s[i] * s[3];
                    }
                    acc[3] += s[3];
                }
            }
            let a = acc[3] / (SS * SS) as f32;
            let c = |i: usize| if acc[3] > 0.0 { acc[i] / acc[3] } else { 0.0 };
            out.extend([c(0), c(1), c(2), a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    out
}

fn png(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut e = png::Encoder::new(&mut bytes, size, size);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(rgba).unwrap();
    bytes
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

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = std::env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    scenes(out);
    let images: Vec<(u32, Vec<u8>)> = SIZES.iter().map(|&s| (s, draw(s))).collect();
    std::fs::write(out.join("icon.png"), png(256, &images.last().unwrap().1)).unwrap();
    let entries: Vec<(u32, Vec<u8>)> = images
        .iter()
        .map(|(s, px)| {
            let data = if *s >= 256 { png(*s, px) } else { dib(*s, px) };
            (*s, data)
        })
        .collect();
    let ico_path = out.join("icon.ico");
    std::fs::write(&ico_path, ico(&entries)).unwrap();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let rc = out.join("icon.rc");
        let path = ico_path.display().to_string().replace('\\', "/");
        std::fs::write(&rc, format!("1 ICON \"{path}\"\n")).unwrap();
        embed_resource::compile(&rc, embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
