#![forbid(unsafe_code)]

mod alarm;
mod all;
mod connection;
mod desktop;
mod firmware;
mod functions;
mod guests;
mod harness;
mod image;
mod links;
mod lint;
mod rearm;
mod release;
mod scanner;
mod trial;

use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "cargo xtask keyboards
cargo xtask screenshots
cargo xtask package-desktop [version]
cargo xtask release
cargo xtask flash-defy-wired-halves (--check | --install | --restore) <stock-2.6.0-directory>
cargo xtask flash-moonlander <backup> [--image FILE] [--install SHA256]
cargo xtask web-firmware [previous-manifest.json]
cargo xtask scanner-test [--budget | --cold-cable DIR | --service-loader ZIP IMAGE...]
cargo xtask scanner-budget [--replay | --monitor | --dock | --dock-catalogue]
cargo xtask firmware [<vendor>[/<model>[/<board>]]]
cargo xtask all [--jobs <n>] [--only <name>[,<name>...]] [--list]
cargo xtask links [--rewrite <moves.tsv>]
cargo xtask image bin <elf> <output.bin>
cargo xtask image baseline <elf> <record>
cargo xtask image compare <elf> <record> [--exact]
cargo xtask image functions <base.elf> <new.elf> [<old>=<new> ...]
cargo xtask lint-cfg
cargo xtask check-guests
cargo xtask connection
cargo xtask connection --replay plain [--trace-stack]
cargo xtask connection --samples
cargo xtask rearm [--registration [--spi-diagnostics]] [--trace-expiry] [--trace-stack]
cargo xtask trial --rf-controller-check
cargo xtask trial --dock-check
cargo xtask trial --dock-config-check
cargo xtask trial --dock-recovery-check
cargo xtask trial --rf-controller-trial
cargo xtask trial --rf-runtime-check
cargo xtask trial --rf-runtime-trial
cargo xtask trial --keyhoarder-survey
cargo xtask trial --paged-trial <scanner-budget-clock-build>
cargo xtask trial --pairing-survey
cargo xtask trial [--historical] [--candidate] [--bounded-clocks] [--rc-trial] [--n2-reboot] [--spi-diagnostics] [--settings-diagnostics] [--first-save [--half-probe | --half-capture | --half-recovery | --recovery-update | --radio-trial] (--upgrade | --review-sha256 <hex>)]
cargo xtask rc [--half-probe | --half-capture | --half-recovery]
cargo xtask alarm [--first-save | --entry legacy|key]";

fn root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .nth(2)
        .expect("xtask lives at tools/xtask")
        .to_path_buf()
}

fn screenshots(root: &Path) -> Result<()> {
    let output = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root)
        .args(["run", "--locked", "--quiet", "-p", "configurator"])
        .args(["--example", "screenshots"])
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "Screenshot generation failed ({})\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    print!("{}", String::from_utf8_lossy(&output.stdout));
    Ok(())
}

fn run(args: &[String]) -> Result<()> {
    let root = root();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [
            "flash-defy-wired-halves",
            mode @ ("--check" | "--install" | "--restore"),
            folder,
        ] => firmware::wired_halves(&root, mode, folder.as_ref()),
        ["scanner-test", rest @ ..] => scanner::test(&root, rest),
        ["release"] => release::prepare(&root),
        ["package-desktop"] => desktop::package(&root, None),
        ["package-desktop", version] => desktop::package(&root, Some(version)),
        ["flash-moonlander", rest @ ..] => moonlander_tools::run(rest),
        ["links"] => links::check(&root),
        ["links", "--rewrite", moves] => links::rewrite(&root, &root.join(moves)),
        ["image", "bin", elf, output] => {
            let image = image::application_image(&std::fs::read(elf)?)?;
            std::fs::write(output, &image)?;
            println!("Wrote {} bytes to {output}", image.len());
            Ok(())
        }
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
        ["keyboards"] => firmware::list(),
        ["screenshots" | "screenshot"] => screenshots(&root),
        ["scanner-budget"] => trial::scanner_budget(&root, trial::ScannerCheck::Size),
        ["scanner-budget", "--dock-catalogue"] => {
            trial::scanner_budget(&root, trial::ScannerCheck::DockCatalogue)
        }
        ["scanner-budget", "--dock"] => trial::dock_scanner(&root),
        ["scanner-budget", "--replay"] => trial::scanner_budget(&root, trial::ScannerCheck::Replay),
        ["scanner-budget", "--monitor"] => {
            trial::scanner_budget(&root, trial::ScannerCheck::Monitor)
        }
        ["web-firmware"] => firmware::web(&root, None),
        ["web-firmware", path] => firmware::web(&root, Some(path.as_ref())),
        ["firmware"] => firmware::build(&root, None, &[]),
        ["firmware", filter, extra @ ..] => firmware::build(&root, Some(filter), extra),
        ["all", rest @ ..] => all::run(&root, rest),
        ["connection"] => connection::run(&root),
        ["connection", "--samples"] => connection::samples(&root),
        ["rearm", rest @ ..] => rearm::run(&root, &rearm::Options::parse(rest)?),
        ["trial", rest @ ..] => trial::run(&root, trial::Options::parse(rest)?),
        ["rc"] => trial::rc(&root, None),
        ["rc", "--half-probe"] => trial::rc(&root, Some(trial::HalfDiagnostic::Probe)),
        ["rc", "--half-capture"] => trial::rc(&root, Some(trial::HalfDiagnostic::Capture)),
        ["rc", "--half-recovery"] => trial::rc(&root, Some(trial::HalfDiagnostic::Recovery)),
        ["alarm"] => alarm::run(&root, false, None),
        ["alarm", "--first-save"] => alarm::run(&root, true, None),
        ["alarm", "--entry", "legacy"] => alarm::run(&root, false, Some(alarm::Entry::Legacy)),
        ["alarm", "--entry", "key"] => alarm::run(&root, false, Some(alarm::Entry::Key)),
        ["connection", "--replay", "plain", rest @ ..] => {
            let trace = match rest {
                [] => false,
                ["--trace-stack"] => true,
                _ => return Err(USAGE.into()),
            };
            connection::replay(&root, trace)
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
