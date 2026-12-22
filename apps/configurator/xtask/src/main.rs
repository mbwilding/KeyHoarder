//! `cargo config-web build` compiles KeyHoarder for wasm32 and runs wasm-bindgen as a library.
//! `cargo config-web serve [port]` also serves the page on localhost, a secure context for WebHID.

#[path = "../../artwork.rs"]
mod artwork;
mod branding;

use std::{
    error::Error,
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TARGET: &str = "wasm32-unknown-unknown";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap()
        .to_path_buf()
}

fn build() -> Result<PathBuf> {
    let root = root();
    let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&root)
        .args([
            "build",
            "--release",
            "--lib",
            "-p",
            "configurator",
            "--target",
            TARGET,
        ])
        .args(
            std::env::args()
                .any(|a| a == "--offline")
                .then_some("--offline"),
        )
        .status()?;
    if !status.success() {
        return Err("building the wasm library failed".into());
    }
    let wasm = root
        .join("target")
        .join(TARGET)
        .join("release/configurator.wasm");
    let out = root.join("target/web");
    if out.exists() {
        fs::remove_dir_all(&out)?;
    }
    let mut bindgen = wasm_bindgen_cli_support::Bindgen::new();
    bindgen
        .input_path(&wasm)
        .web(true)?
        .out_name("app")
        .typescript(false)
        .remove_producers_section(true);
    bindgen
        .generate(&out)
        .map_err(|e| format!("wasm-bindgen: {e:#}"))?;
    for entry in fs::read_dir(root.join("apps/configurator/assets/web"))? {
        let entry = entry?;
        fs::copy(entry.path(), out.join(entry.file_name()))?;
    }
    branding::write(&out)?;
    if let Some(dir) = std::env::var_os("KEYHOARDER_WEB_FIRMWARE") {
        publish_firmware(&root.join(dir), &out.join("firmware"))?;
    }
    let size = fs::metadata(out.join("app_bg.wasm"))?.len();
    println!("Built {} ({} KiB wasm)", out.display(), size / 1024);
    Ok(out)
}

fn publish_firmware(source: &Path, out: &Path) -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let expected = fs::read_to_string(source.join("SHA256SUMS"))?;
    fs::create_dir(out)?;
    let mut sums = String::new();
    for artifact in keyboards::install_artifacts() {
        let name = format!("{artifact}.bin");
        let bytes = fs::read(source.join(&name))?;
        let mut line = String::new();
        for b in Sha256::digest(&bytes) {
            write!(line, "{b:02x}")?;
        }
        write!(line, "  {name}")?;
        if !expected.lines().any(|entry| entry == line) {
            return Err(format!("Firmware changed during build. Check {name}.").into());
        }
        fs::write(out.join(name), bytes)?;
        sums.push_str(&line);
        sums.push('\n');
    }
    fs::write(out.join("SHA256SUMS"), sums)?;
    Ok(())
}

fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("xml") => "application/xml",
        Some("txt") => "text/plain; charset=utf-8",
        Some("ttf") => "font/ttf",
        _ => "application/octet-stream",
    }
}

fn respond(dir: &Path, mut stream: TcpStream) -> Result<()> {
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let target = line.split_whitespace().nth(1).unwrap_or("/");
    let target = target.split('?').next().unwrap_or("/");
    let relative = if target == "/" {
        "index.html"
    } else {
        target.trim_start_matches('/')
    };
    let path = dir.join(relative);
    let inside = path
        .canonicalize()
        .ok()
        .filter(|p| p.starts_with(dir.canonicalize().unwrap_or_default()));
    match inside.and_then(|p| fs::read(&p).ok().map(|b| (p, b))) {
        Some((path, body)) => {
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                mime(&path),
                body.len()
            )?;
            stream.write_all(&body)?;
        }
        None => write!(
            stream,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )?,
    }
    Ok(())
}

fn serve(dir: &Path, port: u16) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    println!(
        "Serving http://localhost:{port}/ from {}. Open it in Chrome or Edge.",
        dir.display()
    );
    for stream in listener.incoming().flatten() {
        let dir = dir.to_path_buf();
        std::thread::spawn(move || {
            let _ = respond(&dir, stream);
        });
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a != "--offline")
        .collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["build"] => build().map(drop),
        ["serve"] => serve(&build()?, 8000),
        ["serve", port] => serve(&build()?, port.parse()?),
        _ => {
            Err("usage: cargo config-web build | cargo config-web serve [port] [--offline]".into())
        }
    }
}
