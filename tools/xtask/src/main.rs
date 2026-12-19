#![forbid(unsafe_code)]

mod functions;
mod image;
mod links;
mod lint;

use std::{env, path::PathBuf, process::ExitCode};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "cargo xtask links [--rewrite <moves.tsv>]
cargo xtask image baseline <elf> <record>
cargo xtask image compare <elf> <record> [--exact]
cargo xtask image functions <base.elf> <new.elf> [<old>=<new> ...]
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
        ["image", "compare", elf, record, "--exact"] => {
            image::compare(elf.as_ref(), record.as_ref(), true)
        }
        ["image", "functions", base, new, renames @ ..] => {
            let mut table = functions::renames(&root.join("tools/xtask/renames.tsv"))?;
            let extra = renames
                .iter()
                .map(|r| {
                    r.split_once('=')
                        .map(|(a, b)| (a.to_owned(), b.to_owned()))
                        .ok_or(USAGE)
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            table.extend(extra);
            functions::compare(base.as_ref(), new.as_ref(), &table)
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
