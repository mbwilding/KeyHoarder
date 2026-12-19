#![forbid(unsafe_code)]

mod image;
mod links;
mod lint;

use std::{env, path::PathBuf, process::ExitCode};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "cargo xtask links [--rewrite <moves.tsv>]
cargo xtask image baseline <elf> <record>
cargo xtask image compare <elf> <record> [--text-only]
cargo xtask lint-cfg";

fn root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .nth(2)
        .expect("xtask lives at tools/xtask")
        .to_path_buf()
}

fn run(args: &[String]) -> Result<()> {
    let root = root();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["links"] => links::check(&root),
        ["links", "--rewrite", moves] => links::rewrite(&root, &root.join(moves)),
        ["image", "baseline", elf, record] => image::baseline(elf.as_ref(), record.as_ref()),
        ["image", "compare", elf, record] => image::compare(elf.as_ref(), record.as_ref(), false),
        ["image", "compare", elf, record, "--text-only"] => {
            image::compare(elf.as_ref(), record.as_ref(), true)
        }
        ["lint-cfg"] => lint::target_os(&root),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
