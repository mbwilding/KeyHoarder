use crate::{
    Result,
    artwork::{ICON, png},
};
use rune_svg::{FontSet, SvgOptions, render_svg_rgba};
use std::{fmt::Write, fs, path::Path};

pub fn write(out: &Path) -> Result<()> {
    fs::write(out.join("icon.svg"), ICON)?;
    let mut fonts = FontSet::new();
    fonts.add_static_font_bytes(include_bytes!("../../assets/fonts/LibreFranklin-Bold.ttf"))?;
    fonts.add_static_font_bytes(include_bytes!(
        "../../assets/fonts/LibreFranklin-Medium.ttf"
    ))?;
    let options = SvgOptions {
        fonts: Some(fonts.into()),
        ..Default::default()
    };
    let render = |file: &str, width: u32, height: u32, content: &str| -> Result<()> {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">
          <rect width="{width}" height="{height}" fill="#1c1d2c"/>{content}</svg>"##
        );
        let (w, h, _, pixels) = render_svg_rgba(svg.as_bytes(), width, &options)?;
        assert_eq!((w, h), (width, height));
        fs::write(out.join(file), png(w, h, &pixels))?;
        Ok(())
    };
    render(
        "apple-touch-icon.png",
        180,
        180,
        &format!(r#"<g transform="translate(14 14) scale(2.375)">{ICON}</g>"#),
    )?;
    let colours = [
        "#b4f9f8", "#7dcfff", "#7aa2f7", "#6278ed", "#7659d4", "#7145ae", "#50347f", "#392a59",
        "#302744", "#27243a", "#202031",
    ];
    let mut keys = String::new();
    for row in 0usize..7 {
        for col in 0..7 {
            let x = 95 * col;
            let y = 95 * row;
            let fill = colours[col + row.abs_diff(2)];
            write!(
                keys,
                r##"<rect rx="13" x="{x}" y="{y}" width="80" height="88" fill="#21244c"/>
              <rect rx="13" x="{x}" y="{y}" width="80" height="78" fill="{fill}"/>"##
            )?;
        }
    }
    let preview = format!(
        r##"<g transform="translate(800 -65) rotate(16 250 300)">{keys}</g>
        <g transform="translate(73 120) scale(1.95)">{ICON}</g>
        <g font-family="Libre Franklin">
          <text x="76" y="359" font-weight="700" font-size="94" fill="#f0f2f4">KeyHoarder</text>
          <text x="80" y="439" font-weight="500" font-size="37" fill="#c4c9d5">Keyboard firmware and editor</text>
        </g>"##
    );
    render("preview.png", 1200, 630, &preview)
}
