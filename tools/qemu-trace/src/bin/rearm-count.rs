use std::{env, fs};

fn sustained(log: &str) {
    let mut windows = Vec::new();
    let mut edges = 0;
    let mut previous = "";
    for line in log.lines().filter(|line| line.starts_with("Trace ")) {
        let name = line.split_ascii_whitespace().next_back().unwrap();
        if name == previous {
            continue;
        }
        previous = name;
        match name {
            "hid_edge" => edges += 1,
            "drained" => windows.push(core::mem::take(&mut edges)),
            "passed" => {
                assert_eq!(windows.len(), 6);
                for (key, group) in ["Escape", "Backspace"]
                    .into_iter()
                    .zip(windows.as_chunks::<3>().0)
                {
                    assert_eq!((group[0], group[2]), (8, 1));
                    assert_eq!(group[1], 91);
                    eprintln!(
                        "{key} transitions after short stall {}/8, long stall {}/91, final release {}/1",
                        group[0], group[1], group[2]
                    );
                }
                return;
            }
            _ => {}
        }
    }
    panic!("sustained traffic guest failed after {windows:?}");
}

fn stack(symbols: &str, vectors: &[u8]) {
    use std::io::{self, BufRead};
    let pc = |name: &str| {
        let row = symbols.lines().find(|line| line.ends_with(name)).unwrap();
        let addr = u32::from_str_radix(row.split_whitespace().next().unwrap(), 16).unwrap();
        format!("R15={:08x}", addr & !1)
    };
    let start = pc("rearm::burst::profile::paint");
    let end = pc("rearm::burst::profile::peak");
    let top = u32::from_le_bytes(vectors[..4].try_into().unwrap());
    let mut input = io::stdin().lock();
    let mut line = String::new();
    let mut peaks = Vec::new();
    let mut low = None;
    while input.read_line(&mut line).unwrap() != 0 {
        if line.starts_with("R12=") {
            let mut fields = line.split_ascii_whitespace();
            let sp = fields.nth(1).unwrap().strip_prefix("R13=").unwrap();
            let address = fields.nth(1).unwrap();
            if address == start {
                low = Some(top);
            } else if address == end {
                peaks.push(top - low.take().unwrap());
            }
            if let Some(min) = &mut low {
                *min = (*min).min(u32::from_str_radix(sp, 16).unwrap());
            }
        }
        line.clear();
    }
    assert_eq!(peaks.len(), 2);
    assert!(peaks.iter().all(|&bytes| bytes > 0 && bytes < 128 * 1024));
    eprintln!("sampled SP setup={} traffic={}", peaks[0], peaks[1]);
}

fn release_pc(line: &str, previous: &str, releases: &mut Vec<usize>) {
    if previous.ends_with(", #0x104]")
        && previous.contains("str")
        && line.ends_with(", #0x28]")
        && (line.contains("str ") || line.contains("str.w "))
    {
        let base = |s: &str| {
            s.split_once('[')
                .unwrap()
                .1
                .split_once(',')
                .unwrap()
                .0
                .to_owned()
        };
        assert_eq!(base(previous), base(line));
        let pc = usize::from_str_radix(line[2..].split_once(':').unwrap().0, 16).unwrap();
        let clear = usize::from_str_radix(previous[2..].split_once(':').unwrap().0, 16).unwrap();
        assert!((4..=8).contains(&(pc - clear)));
        releases.push(pc);
    }
}

fn expiry(case: usize) {
    use std::io::{self, BufRead};
    let mut input = io::stdin().lock();
    let mut line = String::new();
    let mut prior = String::new();
    let mut releases = Vec::new();
    let mut inside = false;
    let mut count = 0usize;
    let mut handlers = Vec::new();
    let mut stops = Vec::new();
    let mut samples = Vec::new();
    let mut commit = None;
    let mut finish = None;
    let mut arrivals = [0; 2];
    let mut committed = false;
    let mut staggered = false;
    let mut usb = None;
    let mut drain = Vec::new();
    while input.read_line(&mut line).unwrap() != 0 {
        let row = line.trim_end();
        if row.starts_with("0x") {
            release_pc(row, &prior, &mut releases);
            if !row.contains("movs ") && !row.contains("mov.w ") {
                prior.clear();
                prior.push_str(row);
            }
        } else if row.starts_with("Trace ") {
            if row.ends_with(" expiry_begin") {
                inside = true;
            } else if inside && row.ends_with(" expiry_end") {
                assert_eq!(stops.len(), 2);
                if case >= 442 {
                    let first = (case - 442) % 2;
                    let late = 1 - first;
                    let usb = usb.unwrap();
                    assert_eq!(handlers, [first + 1, late + 1]);
                    assert!(stops[0] < arrivals[late] && arrivals[late] < usb);
                    assert_eq!(stops[1] < usb, case >= 450);
                    println!(
                        "wake case={case} first={} late={} usb={usb} span={count}",
                        stops[0],
                        stops[1] - arrivals[late]
                    );
                    io::copy(&mut input, &mut io::sink()).unwrap();
                    return;
                }
                let draining = committed;
                if case >= 274 && commit.is_some() {
                    assert!(!staggered);
                    staggered = true;
                    let start = commit.take().unwrap();
                    let end = finish.unwrap();
                    let first = (case - 274) % 2;
                    let late = 1 - first;
                    let phase = match case {
                        354..=357 | 434..=437 => 2,
                        358..=361 | 438..=441 => 4,
                        _ => (case - 274) / 4,
                    };
                    assert_eq!(handlers, [first + 1, late + 1]);
                    assert_eq!(arrivals[first], 0);
                    assert!(arrivals[late] > start);
                    let during = phase >= 5;
                    assert_eq!(arrivals[late] < end, phase < 2 || during);
                    assert_eq!(stops[0] < end, matches!(phase, 1 | 2 | 4) || during);
                    if during {
                        assert!(stops[0] < arrivals[late]);
                        let serviced = stops[1] < end;
                        let expected = match case {
                            362..=397 => (case - 362) / 4 <= late * 4,
                            398..=433 => true,
                            _ => match (case - 294) / 4 {
                                0 | 1 => true,
                                2 | 3 => late == 1,
                                4 => false,
                                5..=14 => true,
                                _ => unreachable!(),
                            },
                        };
                        assert_eq!(
                            serviced, expected,
                            "unexpected service timing for case {case}"
                        );
                        println!(
                            "poll case={case} offset={} serviced={serviced} span={}",
                            arrivals[late] - start,
                            end - start
                        );
                    } else {
                        assert_eq!(stops[1] < end, phase == 1);
                    }
                    // A lone request serviced before USB always releases first.
                    if (matches!(phase, 2 | 4) || during) && first == 1 {
                        stops.swap(0, 1);
                    }
                    for i in 0..2 {
                        stops[i] -= arrivals[i];
                    }
                    println!(
                        "split case={case} first={first} arrivals={arrivals:?} service={start}..{end} wait={stops:?}"
                    );
                } else if let Some(start) = commit.take() {
                    assert!(!committed);
                    let end = finish.unwrap();
                    let variant = (case - 56) % 7;
                    if variant == 0 {
                        assert_eq!(handlers, [1, 2]);
                        arrivals = [0; 2];
                    } else {
                        let late = variant % 2;
                        assert_eq!(handlers, [2 - late, 1 + late]);
                        assert!((start..end).contains(&arrivals[late]));
                        let percent: usize = 100 * (arrivals[late] - start) / (end - start);
                        let target = [10, 50, 90][(variant - 1) / 2];
                        assert!(
                            percent.abs_diff(target) <= 3,
                            "case {case} arrived at {percent}%"
                        );
                    }
                    assert!(end < stops[0]);
                    // The bridge polls socket one then two after both read requests have latched.
                    let wait = [stops[0] - arrivals[0], stops[1] - arrivals[1]];
                    committed = true;
                    println!(
                        "chord case={case} first={} arrivals={arrivals:?} commit={start}..{end} span={} wait={wait:?}",
                        handlers[0],
                        end - start
                    );
                } else {
                    assert_eq!(handlers, [1, 2]);
                }
                arrivals = [0; 2];
                if draining {
                    drain.push([stops[0], stops[1]]);
                } else {
                    samples.push([stops[0], stops[1]]);
                }
                finish = None;
                stops.clear();
                handlers.clear();
                count = 0;
                inside = false;
            } else if inside {
                if row.ends_with(" wake_usb") {
                    usb.get_or_insert(count);
                }
                if row.ends_with(" commit_begin") {
                    commit.get_or_insert(count);
                }
                if row.ends_with(" commit_end") {
                    finish.get_or_insert(count);
                }
                for (socket, name) in [" TWISPI1", " SPI2"].iter().enumerate() {
                    if row.ends_with(name) && handlers.last() != Some(&(socket + 1)) {
                        arrivals[socket] = count;
                        handlers.push(socket + 1);
                    }
                }
                if !handlers.is_empty() {
                    count += 1;
                    let pc = usize::from_str_radix(row.split('/').nth(1).unwrap(), 16).unwrap();
                    if releases.contains(&pc) {
                        stops.push(count);
                    }
                }
            }
        }
        line.clear();
    }
    assert!(!inside && samples.len() >= 3);
    if case >= 154 {
        assert_eq!(staggered, case >= 274);
        assert!(!committed);
        let work = &samples[1..];
        let peak = work.iter().max_by_key(|s| s[0].max(s[1])).unwrap();
        let total: usize = work.iter().map(|s| s[0].max(s[1])).sum();
        println!(
            "retry case={case} polls={} peak={peak:?} sum={total} waits={work:?}",
            work.len()
        );
        return;
    }
    assert_eq!(case >= 56, committed);
    if case >= 56 {
        let peak = drain.iter().max_by_key(|s| s[1]).unwrap();
        println!("unblock case={case} polls={} peak={peak:?}", drain.len());
    }
    let work = &samples[2..];
    let peak = work.iter().max_by_key(|s| s[1]).unwrap();
    let total: usize = work.iter().map(|s| s[1]).sum();
    let before_commit = work.len() - 1;
    let scans = if case >= 56 { 2 } else { before_commit };
    if scans < before_commit {
        let reconstruction = &work[scans..before_commit];
        let peak = reconstruction.iter().max_by_key(|s| s[1]).unwrap();
        println!(
            "rebuild case={case} polls={} peak={peak:?}",
            reconstruction.len()
        );
    }
    let scan = work[..scans].iter().map(|s| s[1]).max().unwrap_or(0);
    println!(
        "expiry case={case} polls={} status={:?} control={:?} scan={scan} peak={peak:?} final={:?} sum={total}",
        work.len(),
        samples[0],
        samples[1],
        work.last().unwrap()
    );
}

fn main() {
    let args: Vec<_> = env::args().collect();
    if args[1] == "--expiry" {
        return expiry(args[2].parse().unwrap());
    }
    if args[1] == "--stack" {
        return stack(
            &fs::read_to_string(&args[2]).unwrap(),
            &fs::read(&args[3]).unwrap(),
        );
    }
    let log = fs::read_to_string(&args[1]).unwrap();
    let config = args[2].parse::<usize>().unwrap();
    if config == 131 {
        return sustained(&log);
    }
    let burst = config == 67;
    let mut reports = Vec::new();
    let mut in_report = false;
    let stock = config & 3 == 0;
    let irq = config & 3 == 2;
    let paired = config & 4 != 0;
    let deferred = config & 32 != 0;
    let second = config & 16 != 0;
    let expected = if paired { 2 } else { 1 };
    let mut releases = Vec::new();
    if stock {
        releases.push(0x3c020);
    }
    let mut previous = "";
    let mut measured = false;
    let mut started = false;
    let mut count = 0;
    let mut stops = Vec::new();
    let mut resume = None;
    let mut handlers = Vec::new();
    let mut swi = false;
    let mut passed = false;
    for line in log.lines() {
        if line.starts_with("0x") {
            if !stock {
                release_pc(line, previous, &mut releases);
                if !line.contains("movs ") && !line.contains("mov.w ") {
                    previous = line;
                }
            }
            continue;
        }
        if !line.starts_with("Trace ") {
            continue;
        }
        let pc = usize::from_str_radix(line.split('/').nth(1).unwrap(), 16).unwrap();
        if line.ends_with(" measure") || burst && line.ends_with(" burst_start") {
            if started {
                resume.get_or_insert(count);
            }
            measured = true;
        }
        if line.ends_with(" passed") {
            passed = true;
            break;
        }
        if !measured {
            continue;
        }
        if stock {
            if !(0x2e000..0x51dac).contains(&pc) {
                continue;
            }
            if matches!(pc, 0x3c058 | 0x3c068) {
                handlers.push(pc);
            }
            started = true;
        } else {
            if line.ends_with(" TWISPI1") || line.ends_with(" SPI2") {
                started = true;
                let socket = if line.ends_with(" SPI2") { 2 } else { 1 };
                if handlers.last() != Some(&socket) {
                    handlers.push(socket);
                }
            }
            swi |= line.ends_with(" EGU0_SWI0");
        }
        if !started {
            continue;
        }
        count += 1;
        if burst {
            let hid = line.ends_with(" mixed_hid");
            if hid && !in_report {
                reports.push(count);
            }
            in_report = hid;
            if reports.len() == 8 {
                measured = false;
            }
        }
        if releases.contains(&pc) {
            stops.push(count);
        }
    }
    assert!(passed, "guest failed for {config}");
    if burst {
        assert_eq!(handlers, [1, 2]);
        assert_eq!(reports.len(), 8);
        assert_eq!(stops.len(), 2);
        assert!(stops[1] < reports[0]);
        eprintln!("Burst release {stops:?}, keyboard IN {reports:?}");
        return;
    }
    assert_eq!(stops.len(), expected);
    assert_eq!(swi, irq);
    let ports: Vec<_> = if paired {
        vec![1, 2]
    } else if second {
        vec![2]
    } else {
        vec![1]
    };
    if deferred {
        assert!(stock && paired);
        assert_eq!(handlers, [0x3c058, 0x3c068, 0x3c058, 0x3c068]);
    } else if stock {
        assert_eq!(
            handlers,
            ports
                .iter()
                .flat_map(|&p| [if p == 1 { 0x3c058 } else { 0x3c068 }; 2])
                .collect::<Vec<_>>()
        );
    } else {
        assert_eq!(handlers, ports);
    }
    let resume = resume.unwrap();
    assert!(
        resume >= stops[expected - 1],
        "release escaped into foreground work"
    );
    println!(
        "{} {} {} {} {} {} {}",
        ["stock", "thread", "irq"][config & 3],
        config >> 8,
        if paired {
            "both"
        } else if second {
            "two"
        } else {
            "one"
        },
        if deferred {
            "deferred"
        } else if config & 8 != 0 {
            "busy"
        } else {
            "idle"
        },
        stops[0],
        stops.get(1).copied().unwrap_or_default(),
        resume
    );
}
