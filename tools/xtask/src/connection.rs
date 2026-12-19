//! The release connection replay, formerly `tools/connection/run.sh`.

use crate::{
    Result,
    harness::{Expect, Guest, Load, TARGET, cargo, check, out_dir, section, stock, symbol},
};
use std::{ffi::OsStr, fs, path::Path, process::Command, time::Duration};

const SUMMARY: [&str; 26] = [
    "seal",
    "layout",
    "header",
    "idle",
    "colour",
    "shift",
    "combos",
    "keymaps",
    "macros",
    "eeprom",
    "poll",
    "interrupts",
    "callbacks",
    "selector",
    "radio",
    "peers",
    "channels",
    "pipe",
    "gateway",
    "link",
    "hands",
    "broadcast",
    "battery",
    "hardware",
    "timings",
    "brightness",
];

const EXPECTED: &[Expect<'static>] = &[
    Expect::Line("wired startup matched 16 stock CONNECTED schedules"),
    Expect::Line("eeprom matched two release MBR layouts"),
    Expect::Line("seal compared 2049 partial images and 4102 journal boundaries"),
    Expect::Line("eeprom matched 128 BLE timer schedules"),
    Expect::Line("eeprom matched 2048 schedules and 56320 stock yields"),
    Expect::Prefix("callbacks matched"),
    Expect::Prefix("interrupts matched 7296"),
    Expect::Prefix("interrupts matched 4096"),
    Expect::Line("seal matched 48 incomplete short retries and 48 full repairs"),
    Expect::Line("seal matched 256 packet boundary stalls with 96 stock shifts"),
    Expect::Line("seal matched 160 table stalls with 48 stock shifts"),
    Expect::Line("seal matched 416 decimal input stalls with 144 stock divergences"),
    Expect::Line("seal matched 514 numeric modes and 22 direction changes"),
    Expect::Line(
        "seal checked 148 malformed and partial restores with 42 consumed commands and 94 differences",
    ),
    Expect::Line("seal checked 54 numeric separators, 24 untrimmed suffixes and 2 palette formats"),
    Expect::Line("first save matched stock pages and cold reads"),
    Expect::Line("seal matched async volume after 34 requests and 42 cold reads"),
    Expect::Line("seal confirmed 42 mode commands consumed around the client timeout"),
    Expect::Line("seal confirmed 16 readbacks consumed across 8 stalled setters"),
    Expect::Line("seal matched 86 profile edits and 172 readbacks"),
    Expect::Line("seal confirmed 38 interrupted command names"),
    Expect::Line("seal covered 43 backup commands in both directions"),
    Expect::Line("seal matched 400 other serial preference edits"),
    Expect::Line("seal matched 320 serial timing edits"),
    Expect::Line("seal confirmed 44 single decimal truncations"),
    Expect::Line("seal matched 49224 journal boundaries and 12 unchanged retries"),
    Expect::Line("seal matched 72 warm and 72 cold repeated uploads"),
    Expect::Line("seal matched 12 release saves and 72 timed uploads"),
    Expect::Line("seal matched 12 save orders and 72 complete buffers"),
    Expect::Line("seal matched 40 serial table transfers and 80 readbacks"),
    Expect::Line("seal matched 1034 decimal edits and 3102 readbacks"),
    Expect::Line("seal matched 624 serial replies"),
    Expect::Line("seal matched 196608 header cases"),
    Expect::Line("layout matched 8184 live mode switches"),
    Expect::Line("layout matched 160 factory words and 10240 layer stacks"),
    Expect::Line("layout matched 222 double edits and cold rebuilds"),
    Expect::Line("header confirmed 2 invalid stock layer transitions"),
    Expect::Line("header matched 6144 layer edits and 30 mode switches"),
    Expect::Line("idle matched 2052 timer and sleep edits"),
    Expect::Line("colour matched 16 palette prefixes"),
    Expect::Line("colour matched 890 packed prefixes"),
    Expect::Line("shift matched 1558 Auto Shift and Caps Word edits"),
    Expect::Line("shift matched 1024 paired starts"),
    Expect::Line("combos matched 4096 stock starts"),
    Expect::Line("combos matched 289 uploads and 22 timing edits"),
    Expect::Line("keymaps matched 192 cold role rebuilds"),
    Expect::Line("keymaps matched 160 live role replacements"),
    Expect::Line("keymaps matched 32 role tables"),
    Expect::Line("keymaps matched 800 uploads and readbacks"),
    Expect::Line("macros matched 2303 uploads and readbacks"),
    Expect::Line("macros checked 120 shortened tables and 14640 playback comparisons"),
    Expect::Prefix("poll matched"),
    Expect::Prefix("selector passed"),
    Expect::Line("peers matched 1089 name responses and 528 retained tails"),
    Expect::Line("peers matched 820 connection and name saves"),
    Expect::Line("channels matched 480 delayed metadata switches"),
    Expect::Prefix("channels passed"),
    Expect::Prefix("pipe drained 5632"),
    Expect::Prefix("pipe passed"),
    Expect::Prefix("gateway passed"),
    Expect::Prefix("hands passed"),
    Expect::Prefix("broadcast passed"),
    Expect::Prefix("brightness matched"),
    Expect::Prefix("battery passed"),
    Expect::Prefix("battery matched"),
    Expect::Prefix("hardware matched both"),
    Expect::Prefix("hardware matched 262144"),
    Expect::Prefix("timings matched 131072"),
    Expect::Prefix("timings matched 786432"),
    Expect::Prefix("timings matched 393216"),
    Expect::Prefix("timings matched 458752"),
    Expect::Prefix("brightness matched 327680"),
    Expect::Prefix("link passed"),
];

fn build(root: &Path, features: &str, template: Option<&Path>, out: &Path) -> Result<()> {
    let mut args = vec![
        "build",
        "--profile",
        "guest",
        "--target",
        TARGET,
        "-p",
        "connection-guest",
    ];
    if !features.is_empty() {
        args.extend(["--features", features]);
    }
    let env: Vec<(&str, &OsStr)> = template
        .map(|t| vec![("CONNECTION_TEMPLATE", t.as_os_str())])
        .unwrap_or_default();
    cargo(root, &args, &env)?;
    fs::copy(root.join("target").join(TARGET).join("guest/guest"), out)?;
    Ok(())
}

pub fn run(root: &Path, template: bool) -> Result<()> {
    let out = out_dir(root, "connection")?;
    let image = stock(root)?;
    fs::write(out.join("stock.bin"), &image)?;
    let mut pairs = 9060;
    let mut features = String::new();
    let mut public = None;
    if template {
        cargo(
            root,
            &[
                "run",
                "-p",
                "neuron-inspect",
                "--features",
                "recovery",
                "--example",
                "bazecor-template",
            ],
            &[],
        )?;
        cargo(
            root,
            &[
                "test",
                "-p",
                "dygma-neuron-wireless",
                "--test",
                "usb",
                "--",
                "--ignored",
                "--exact",
                "sockets::journal::profile::bundled_wireless_template_after_each_acknowledgement",
            ],
            &[],
        )?;
        features.push_str("bazecor-template");
        public = Some(out.join("public-template.txt"));
        pairs = 9296;
    }
    let guest = out.join("guest.elf");
    build(root, &features, public.as_deref(), &guest)?;
    let mut result = Guest {
        machine: "mps2-an386",
        kernel: &guest,
        loads: vec![Load::File(&out.join("stock.bin"), 0x27000)],
        extra: Vec::new(),
        timeout: Duration::from_secs(45),
        semihosting: true,
    }
    .run()?;
    fs::write(out.join("rf.bin"), &image[..28672])?;
    let interrupts = out.join("interrupts.elf");
    build(root, "irq-replay", None, &interrupts)?;
    result.push_str(
        &Guest {
            machine: "mps2-an511",
            kernel: &interrupts,
            loads: vec![Load::File(&out.join("rf.bin"), 0x27000)],
            extra: Vec::new(),
            timeout: Duration::from_secs(20),
            semihosting: true,
        }
        .run()?,
    );
    fs::write(out.join("result"), &result)?;
    let pairs = format!("seal matched {pairs} queued command pairs");
    let mut expected: Vec<&Expect<'_>> = EXPECTED.iter().collect();
    let pairs_line = Expect::Line(&pairs);
    expected.push(&pairs_line);
    let template_line = Expect::Line("seal matched 60 template edits and 172 readbacks");
    if template {
        expected.push(&template_line);
    }
    let owned: Vec<Expect<'_>> = expected
        .into_iter()
        .map(|e| match e {
            Expect::Line(l) => Expect::Line(l),
            Expect::Prefix(p) => Expect::Prefix(p),
        })
        .collect();
    check(&result, &owned)?;
    for line in result.lines() {
        if SUMMARY.iter().any(|p| {
            line.strip_prefix(p)
                .is_some_and(|rest| rest.starts_with(' '))
        }) {
            println!("{line}");
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Replay {
    Plain,
    Markers,
    Startup,
    Timings,
    Journal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stack {
    Off,
    Sample,
    All,
}

fn icount() -> Vec<String> {
    ["-icount", "shift=3,align=off,sleep=off"]
        .map(String::from)
        .to_vec()
}

/// The firmware RF replay example, formerly `tools/connection/replay.sh`.
pub fn replay(root: &Path, replay: Replay, stack: Stack) -> Result<()> {
    let out = out_dir(root, "connection")?;
    let (mode, sample, journal, expected) = match replay {
        Replay::Plain => (1, 0, false, "journal recovered 68 interrupted uploads"),
        Replay::Journal => (1, 0, true, "journal recovered 68 interrupted uploads"),
        Replay::Markers => (1, 0, true, "journal recovered 142 interrupted uploads"),
        Replay::Startup => (2, 3, true, "startup recovered 204 interrupted repairs"),
        Replay::Timings => (4, 5, true, "timings recovered 170 interrupted repairs"),
    };
    let features = if journal {
        "rf-replay,settings-replay"
    } else {
        "rf-replay"
    };
    let markers = std::ffi::OsString::from("1");
    let env: Vec<(&str, &OsStr)> = if replay == Replay::Markers {
        vec![("DEFY_RF_MARKERS", &markers)]
    } else {
        Vec::new()
    };
    cargo(
        root,
        &[
            "build",
            "--release",
            "--target",
            TARGET,
            "-p",
            "dygma-neuron-wireless",
            "--example",
            "rf-replay",
            "--features",
            features,
        ],
        &env,
    )?;
    let elf = root
        .join("target")
        .join(TARGET)
        .join("release/examples/rf-replay");
    let vectors = out.join("replay.bin");
    fs::write(&vectors, section(&elf, ".vector_table")?)?;
    let guest = |cuts: u32| Guest {
        machine: "mps2-an386",
        kernel: &elf,
        loads: vec![Load::File(&vectors, 0), Load::Word(0x2000_1000, cuts)],
        extra: Vec::new(),
        timeout: Duration::from_secs(10),
        semihosting: true,
    };
    let mut plain = guest(mode);
    plain.extra = icount();
    let log = plain.run()?;
    fs::write(out.join("replay.log"), &log)?;
    print!("{log}");
    let mut expect = vec![Expect::Line("replay passed")];
    if journal {
        expect.push(Expect::Line(expected));
    }
    check(&log, &expect)?;
    if stack == Stack::Off {
        return Ok(());
    }
    let cuts = if stack == Stack::All { mode } else { sample };
    cargo(
        root,
        &[
            "build",
            "--release",
            "-p",
            "neuron-inspect",
            "--example",
            "focus-trace",
        ],
        &[],
    )?;
    let floor = format!("{:x}", symbol(&elf, "_stack_end")?);
    let mut traced = guest(cuts);
    traced.extra = ["-d", "cpu,exec,nochain", "-D", "/dev/stdout"]
        .map(String::from)
        .to_vec();
    traced.timeout = Duration::from_secs(600);
    let mut analyser = Command::new(root.join("target/release/examples/focus-trace"));
    analyser.args(["--rf-stack", &floor]);
    let log = traced.run_into(Some(&mut analyser))?;
    fs::write(out.join("replay-stack.log"), &log)?;
    let mut expect = vec![Expect::Line("replay passed")];
    if journal && cuts == mode {
        expect.push(Expect::Line(expected));
    }
    check(&log, &expect)
}

/// The RF sample queue timing example, formerly `tools/connection/samples.sh`.
pub fn samples(root: &Path) -> Result<()> {
    let out = out_dir(root, "connection")?;
    cargo(
        root,
        &[
            "build",
            "--release",
            "--target",
            TARGET,
            "-p",
            "dygma-neuron-wireless",
            "--example",
            "rf-samples",
            "--features",
            "device",
        ],
        &[],
    )?;
    let elf = root
        .join("target")
        .join(TARGET)
        .join("release/examples/rf-samples");
    let vectors = out.join("samples.bin");
    fs::write(&vectors, section(&elf, ".vector_table")?)?;
    let log = Guest {
        machine: "mps2-an386",
        kernel: &elf,
        loads: vec![Load::File(&vectors, 0)],
        extra: icount(),
        timeout: Duration::from_secs(10),
        semihosting: true,
    }
    .run()?;
    fs::write(out.join("samples.log"), &log)?;
    print!("{log}");
    check(&log, &[Expect::Line("samples passed")])
}
