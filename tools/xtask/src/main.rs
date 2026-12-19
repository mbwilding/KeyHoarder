#![forbid(unsafe_code)]

mod alarm;
mod all;
mod connection;
mod dma;
mod functions;
mod guests;
mod harness;
mod image;
mod journal;
mod links;
mod lint;
mod rearm;
mod trial;

use std::{env, path::PathBuf, process::ExitCode};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "cargo xtask all [--jobs <n>] [--only <name>[,<name>...]] [--list]
cargo xtask links [--rewrite <moves.tsv>]
cargo xtask image baseline <elf> <record>
cargo xtask image compare <elf> <record> [--exact]
cargo xtask image functions <base.elf> <new.elf> [<old>=<new> ...]
cargo xtask lint-cfg
cargo xtask check-guests
cargo xtask connection [--template]
cargo xtask connection --replay <plain|journal|markers|startup|timings> [--trace-stack [all]]
cargo xtask connection --samples
cargo xtask dma --polls 8|64 --first-socket 1|2
cargo xtask rearm [--registration [--spi-diagnostics]] [--trace-expiry] [--trace-stack]
cargo xtask trial [--historical] [--candidate] [--bounded-clocks] [--rc-trial] [--n2-reboot] [--spi-diagnostics] [--settings-diagnostics] [--first-save --review-sha256 <hex>]
cargo xtask rc
cargo xtask alarm [--first-save | --entry legacy|key]
cargo xtask journal [--n2] [--volume [--stagger|--compare] [--trace] [--stack]] [--parts] [--split] [--mode] [--later] [--cuts 1|edit|repeat] [--trace] [--trace-stack]";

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
        ["check-guests"] => guests::check(&root),
        ["all", rest @ ..] => all::run(&root, rest),
        ["connection"] => connection::run(&root, false),
        ["connection", "--template"] => connection::run(&root, true),
        ["connection", "--samples"] => connection::samples(&root),
        ["dma", "--polls", polls, "--first-socket", first] => dma::run(&root, polls, first),
        ["rearm", rest @ ..] => rearm::run(&root, &rearm::Options::parse(rest)?),
        ["trial", rest @ ..] => trial::run(&root, trial::Options::parse(rest)?),
        ["rc"] => trial::rc(&root),
        ["alarm"] => alarm::run(&root, false, None),
        ["alarm", "--first-save"] => alarm::run(&root, true, None),
        ["alarm", "--entry", "legacy"] => alarm::run(&root, false, Some(alarm::Entry::Legacy)),
        ["alarm", "--entry", "key"] => alarm::run(&root, false, Some(alarm::Entry::Key)),
        ["journal", rest @ ..] => journal::run(&root, &journal::Options::parse(rest)?),
        ["connection", "--replay", mode, rest @ ..] => {
            use connection::{Replay, Stack};
            let replay = match *mode {
                "plain" => Replay::Plain,
                "journal" => Replay::Journal,
                "markers" => Replay::Markers,
                "startup" => Replay::Startup,
                "timings" => Replay::Timings,
                _ => return Err(USAGE.into()),
            };
            let stack = match rest {
                [] => Stack::Off,
                ["--trace-stack"] => Stack::Sample,
                ["--trace-stack", "all"] => Stack::All,
                _ => return Err(USAGE.into()),
            };
            connection::replay(&root, replay, stack)
        }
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
