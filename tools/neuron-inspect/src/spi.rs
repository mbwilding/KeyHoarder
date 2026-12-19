use super::{
    Link, Result, USAGE,
    enumeration::{Profile, Watch},
    focus, transport,
};
use dygma_device::diagnostic_wire::{EXTRA_WORDS, LENGTHS, LIVE_WORDS, Live, RTC_MASK, VERSION};
use std::{
    ffi::OsString,
    time::{Duration, Instant},
};

pub fn run(args: &[OsString]) -> Result<()> {
    let (mode, rest) = args.split_first().ok_or(USAGE)?;
    let preview = match mode.to_str() {
        Some("--diagnose-spi") => {
            "hardware.spi (twice for live diagnostics, two seconds apart) and both side IDs"
        }
        Some("--diagnose-settings") => "hardware.settingsPages (boot snapshot only)",
        _ => return Err(USAGE.into()),
    };
    let path = match rest {
        [] => {
            println!("Offline preview. Would check Rust identity and read {preview}.");
            return Ok(());
        }
        [flag, path] if flag == "--port" => path
            .to_str()
            .filter(|p| !p.is_empty() && !p.starts_with('-'))
            .ok_or(USAGE)?,
        _ => return Err(USAGE.into()),
    };
    let watch = Watch::application(path, Profile::Embassy)?;
    let mut port = transport::application(path)?;
    if Watch::application(path, Profile::Embassy)? != watch {
        return Err("application identity changed".into());
    }
    port.settle();
    if mode == "--diagnose-settings" {
        return settings_pages(port.as_mut());
    }
    inspect(port.as_mut())
}

pub(super) fn settings_pages(port: &mut (impl Link + ?Sized)) -> Result<()> {
    focus::identify(port, Profile::Embassy)?;
    let reply = focus::setting(port, "hardware.settingsPages", None)?;
    let fields = reply.split(' ').collect::<Vec<_>>();
    let (loader, pages) = match fields.as_slice() {
        ["1", "unknown"] => return Err("unrecognised or conflicting settings layout".into()),
        ["1", "failed"] => return Err("settings pages could not be read".into()),
        [
            "1",
            base,
            a @ ("blank" | "occupied"),
            b @ ("blank" | "occupied"),
        ] => {
            let loader = match *base {
                "0x75000" => 0x75000,
                "0x77000" => 0x77000,
                _ => return Err("unknown bootloader address".into()),
            };
            (loader, [*a, *b])
        }
        _ => return Err("missing or unsupported settings diagnostic".into()),
    };
    println!("Boot snapshot for loader {loader:#x}");
    for (i, state) in pages.iter().enumerate() {
        let start = loader - (2 - i) * super::PAGE;
        println!("Settings page {start:#x} is {state}");
    }
    Ok(())
}

pub(super) fn inspect(port: &mut (impl Link + ?Sized)) -> Result<()> {
    inspect_with(port, std::thread::sleep)
}

pub(super) fn inspect_with(
    port: &mut (impl Link + ?Sized),
    wait: impl FnOnce(Duration),
) -> Result<()> {
    focus::identify(port, Profile::Embassy)?;
    let start = Instant::now();
    if let Some(first) = sample(port)? {
        let received = Instant::now();
        wait(Duration::from_secs(2));
        let min = received.elapsed();
        let second = sample(port)?.ok_or("SPI diagnostic version changed")?;
        let max = start.elapsed();
        let (ticks, passes) = second.delta(&first);
        println!(
            "Host interval {} to {} ms, RTC1 delta {ticks} ticks (24 bit), housekeeping delta {passes} passes",
            min.as_millis(),
            max.as_micros().div_ceil(1000)
        );
        for (i, (old, new)) in first.lengths.iter().zip(second.lengths).enumerate() {
            print_lengths(
                i,
                "delta",
                core::array::from_fn(|j| new[j].wrapping_sub(old[j])),
            );
        }
    }
    for (name, id) in [("hardware.sideLeft", "1"), ("hardware.sideRight", "2")] {
        let current = focus::setting(port, name, None)?;
        if current != "0" && current != id {
            return Err("invalid wired side ID".into());
        }
        println!("{name} {current}");
    }
    Ok(())
}

struct Sample {
    live: Live,
    lengths: [[u32; LENGTHS.len()]; 2],
}

impl Sample {
    fn delta(&self, earlier: &Self) -> (u32, u32) {
        (
            self.live.counter.wrapping_sub(earlier.live.counter) & RTC_MASK,
            self.live.passes.wrapping_sub(earlier.live.passes),
        )
    }

    fn decode(words: &[u16]) -> Result<Self> {
        if words.len() != EXTRA_WORDS {
            return Err("invalid SPI diagnostic length".into());
        }
        let values: [u32; EXTRA_WORDS / 2] =
            core::array::from_fn(|i| u32::from(words[2 * i]) | (u32::from(words[2 * i + 1]) << 16));
        let (fields, rest) = values.split_first_chunk::<LIVE_WORDS>().unwrap();
        let live = Live::from(*fields);
        if live.counter > RTC_MASK
            || live.last_tick > RTC_MASK
            || live.prescaler > 4095
            || live.source & !0x30003 != 0
            || live.copy > 3
            || live.status & !0x10003 != 0
            || live.requested > 1
        {
            return Err("invalid live clock state".into());
        }
        Ok(Self {
            live,
            lengths: rest.as_chunks::<{ LENGTHS.len() }>().0.try_into()?,
        })
    }
}

fn print_lengths(i: usize, kind: &str, lengths: [u32; LENGTHS.len()]) {
    print!("Socket {} RX lengths {kind}", i + 1);
    for (label, n) in LENGTHS.iter().zip(lengths) {
        print!(" {label}={n}");
    }
    println!();
}

fn sample(port: &mut (impl Link + ?Sized)) -> Result<Option<Sample>> {
    let line = focus::setting(port, "hardware.spi", None)?;
    let values = line
        .split_ascii_whitespace()
        .map(str::parse::<u16>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let [version, source, copy, status, requested, reset, ports @ ..] = values.as_slice() else {
        return Err("missing or unsupported SPI diagnostics".into());
    };
    let (ports, extra) = ports.split_at_checked(22).ok_or("short SPI snapshot")?;
    let sample = match *version {
        1 if extra.is_empty() => None,
        VERSION => Some(Sample::decode(extra)?),
        _ => return Err("unsupported SPI diagnostic format".into()),
    };
    if *requested > 1 || *reset > 3 {
        return Err("invalid SPI snapshot".into());
    }
    println!(
        "Startup LFCLK source {source}, copy {copy}, running {}, active source {}, requested {requested}, initial reset mask {reset}",
        status >> 8,
        status & 255
    );
    for (i, words) in ports.as_chunks::<11>().0.iter().enumerate() {
        let [
            arm,
            ends,
            first,
            last,
            overflow,
            rejected,
            side,
            connected,
            expired,
            time,
            state,
        ] = words;
        if *arm > 2 || *side > 2 || *connected > 1 || *state > 31 {
            return Err("invalid SPI socket state".into());
        }
        println!(
            "Socket {} arm {arm}, transfers {ends}, first length {first}, last length {last}, invalid DMA {overflow}, rejected slots {rejected}, first ID {side}, ever connected {connected}, idle timeouts {expired}, last ms modulo 65536 {time}, semaphore {}, ACQUIRED {}, END {}, reset high {}",
            i + 1,
            state & 3,
            state >> 2 & 1,
            state >> 3 & 1,
            state >> 4
        );
    }
    if let Some(sample) = &sample {
        let Live {
            counter,
            prescaler,
            source,
            copy,
            status,
            requested,
            passes,
            last_tick,
        } = sample.live;
        println!(
            "RTC1 counter {counter}, prescaler {prescaler}, housekeeping passes {passes}, last completed at RTC1 {last_tick}"
        );
        println!(
            "Live LFCLK source {source}, copy {copy}, running {}, active source {}, requested {requested}",
            status >> 16,
            status & 3
        );
        for (i, lengths) in sample.lengths.iter().enumerate() {
            print_lengths(i, "total", *lengths);
        }
    }
    Ok(sample)
}

#[test]
fn live_snapshot_bounds_and_wrap() {
    let mut words = [0; EXTRA_WORDS];
    let zero = Sample::decode(&words).unwrap();
    words[0] = 65535;
    words[1] = 255;
    words[2] = 4095;
    words[12] = 65535;
    words[13] = 65535;
    let before = Sample::decode(&words).unwrap();
    assert_eq!(zero.delta(&before), (1, 1));
    for (index, bad) in [
        (1, 256),
        (2, 4096),
        (4, 4),
        (6, 4),
        (9, 2),
        (10, 2),
        (15, 256),
    ] {
        let mut invalid = words;
        invalid[index] = bad;
        assert!(Sample::decode(&invalid).is_err());
    }
    assert!(Sample::decode(&words[1..]).is_err());
}
