use keyboard_manifest::{
    Manifest,
    catalogue::{catalogue, check_path},
};
use std::{env, fmt::Write, fs, io::Write as _, path::Path, process::ExitCode};

const USAGE: &str = "cargo keyboard new vendor/model --rows N --columns N\ncargo keyboard check [vendor/model]\ncargo keyboard preview vendor/model";

fn template(id: &str, args: &[String]) -> Result<String, String> {
    let (vendor, model) = id.split_once('/').ok_or(USAGE)?;
    let mut rows = None;
    let mut columns = None;
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let slot = match flag.as_str() {
            "--rows" if rows.is_none() => &mut rows,
            "--columns" if columns.is_none() => &mut columns,
            _ => return Err(USAGE.into()),
        };
        *slot = Some(
            args.next()
                .ok_or(USAGE)?
                .parse::<usize>()
                .map_err(|_| format!("Expected a number after {flag}"))?,
        );
    }
    let (Some(rows @ 1..=8), Some(columns @ 1..=16)) = (rows, columns) else {
        return Err("Specify --rows 1 to 8 and --columns 1 to 16".into());
    };
    let mut text = format!(
        r#"schema = 1

[keyboard]
vendor = "{vendor}"
model = "{model}"
flash_instructions = "Virtual keyboard only."

[usb]
vendor_id = 0
product_id = 0
manufacturer = "{vendor}"

[matrix]
rows = {rows}
columns = {columns}

[features]
animations = false
audio = false
battery = false
bluetooth = false
caps_word = true
chords = true
lighting = false
macros = true
mouse = true
multi = true
rf = false
split = false

[layout]
keys = [
"#
    );
    for y in 0..rows {
        for x in 0..columns {
            writeln!(text, "  {{ at = [{y}, {x}], x = {x}, y = {y} }},").unwrap();
        }
    }
    text.push_str("]\n\n[[layers]]\nname = \"Base\"\nkeys = \"\"\"\n");
    for y in 0..rows {
        for x in 0..columns {
            if x > 0 {
                text.push(' ');
            }
            text.push(char::from(b'A' + ((y * columns + x) % 26) as u8));
        }
        text.push('\n');
    }
    text.push_str("\"\"\"\n");
    Ok(text)
}

fn preview(board: &Manifest) -> String {
    let (width, height) = board.extent();
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-0.5 -0.5 {} {}" fill="whitesmoke" stroke="slategray" stroke-width=".04">"#,
        width + 1.,
        height + 1.
    );
    for key in &board.layout.keys {
        let points = board
            .polygon(key)
            .map(|[x, y]| format!("{x:.3},{y:.3}"))
            .collect::<Vec<_>>()
            .join(" ");
        let [row, col] = key.at;
        writeln!(svg,r#"<polygon points="{points}"/><text x="{}" y="{}" text-anchor="middle" font-family="sans-serif" font-size=".21" fill="midnightblue" stroke="none">{row},{col}</text>"#,key.x+key.w/2.,key.y+key.h/2.+0.065).unwrap();
    }
    svg.push_str("</svg>\n");
    svg
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../keyboards");
    let action = args.first().ok_or(USAGE)?.as_str();
    if action == "--help" {
        println!("{USAGE}");
        return Ok(());
    }
    let id = args.get(1).map(String::as_str);
    if let Some(id) = id {
        check_path(id)?;
    }
    if action == "new" {
        let id = id.ok_or(USAGE)?;
        let text = template(id, &args[2..])?;
        let board = Manifest::parse(&text)?;
        let mut boards = catalogue(&root, None)?;
        boards.push(board);
        keyboard_manifest::catalogue::validate(&boards)?;
        let dir = root.join(id);
        fs::create_dir_all(&dir)?;
        let path = dir.join("keyboard.toml");
        let mut file =
            fs::File::create_new(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        file.write_all(text.as_bytes())?;
        println!("Created keyboards/{id}/keyboard.toml");
        return Ok(());
    }
    if !matches!(action, "check" | "preview")
        || args.len() > 2
        || (action == "preview" && id.is_none())
    {
        return Err(USAGE.into());
    }
    let boards = catalogue(&root, None)?;
    if let Some(id) = id {
        let board = boards
            .iter()
            .find(|b| format!("{}/{}", b.keyboard.vendor, b.keyboard.model) == id)
            .ok_or_else(|| format!("No keyboards/{id}/keyboard.toml"))?;
        println!(
            "{} ({} keys, {} firmware targets)",
            board.name(),
            board.layout.keys.len(),
            board.firmware.len()
        );
        if action == "preview" {
            let path = root
                .parent()
                .unwrap()
                .join("target/keyboard-previews")
                .join(format!("{id}.svg"));
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, preview(board))?;
            println!("{}", path.canonicalize()?.display());
        }
    } else {
        println!("Validated {} keyboards", boards.len());
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_the_full_supported_grid_and_preview() {
        for (r, c) in [(1, 1), (5, 14), (8, 16)] {
            let args = [
                "--columns".into(),
                c.to_string(),
                "--rows".into(),
                r.to_string(),
            ];
            let text = template("example/my-keyboard", &args).unwrap();
            let board = Manifest::parse(&text).unwrap();
            assert_eq!(board.layer_keys(0).unwrap().len(), r * c);
            assert_eq!(preview(&board).matches("<polygon").count(), r * c);
            assert!(board.firmware.is_empty());
        }
        for invalid in ["../bad", "/tmp/bad", "one/two/three", "foo/..", "a/b.c"] {
            assert!(check_path(invalid).is_err());
        }
    }
}
