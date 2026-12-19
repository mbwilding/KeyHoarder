use crate::Result;
use defy_core::focus::{
    Focus,
    image::{
        self,
        journal::{Journal, Operation, Progress, Session},
        writer::{Completion, Input},
    },
};
use serde_json::Value;
use std::collections::HashMap;

pub fn profile_image(data: &[u8], upload: &mut Vec<u8>) -> Result<[u8; image::SIZE]> {
    let mut json: Value = serde_json::from_slice(data)?;
    validated_export(json.clone())?;
    adapt_tables(&mut json)?;
    let commands = entries(&json, Format::Export)?;
    let mut focus = Focus::default();
    for name in std::iter::once("superkeys.map")
        .chain(image::backup_commands().filter(|name| *name != "superkeys.map"))
    {
        let entry = commands
            .iter()
            .find(|e| e.name == name)
            .ok_or("incomplete backup")?;
        write(&mut focus, entry)?;
        upload.extend_from_slice(format!("{} {}\n", entry.name, entry.data).as_bytes());
    }
    command(&mut focus, "led.mode 0")?;
    upload.extend_from_slice(b"led.mode 0\n");
    check(&mut focus, &commands, "first save", false)?;
    let mut pages = [255; image::SIZE];
    image::save(&mut focus, &mut pages).map_err(|_| "image encoding failed")?;
    let mut cold = image::restore(&pages).map_err(|_| "profile cannot cold start")?;
    check(&mut cold, &commands, "first cold start", true)?;
    Ok(pages)
}

pub fn backup(data: &[u8], serial: &str) -> Result<()> {
    let json: Value = serde_json::from_slice(data).map_err(|_| "invalid backup JSON")?;
    if serial.is_empty()
        || !json["neuronID"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(serial))
    {
        return Err("backup identity differs from connected application".into());
    }
    let count = validated_export(json)?.len();
    println!(
        "Backup matches the USB identity. Verified {count} numeric settings in RAM. Pairing excluded."
    );
    Ok(())
}

fn bazecor_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

fn checked_entries(json: &Value, format: Format) -> Result<Vec<(&str, &str)>> {
    let mut entries = HashMap::new();
    let mut ordered = Vec::new();
    for item in json["backup"].as_array().ok_or("missing command list")? {
        let name = item["command"].as_str().ok_or("missing command name")?;
        let value = bazecor_trim(item["data"].as_str().ok_or("missing command data")?);
        if name.is_empty() || entries.insert(name, value).is_some() {
            return Err("empty or duplicate backup command".into());
        }
        ordered.push((name, value));
    }
    for (name, count) in [
        ("keymap.custom", 800),
        ("macros.map", 2048),
        ("superkeys.map", 774),
        ("palette", 64),
        ("colormap.map", 1780),
        ("settings.defaultLayer", 1),
    ] {
        let mut fields = entries
            .get(name)
            .ok_or_else(|| format!("missing {name}"))?
            .split_whitespace();
        let n = fields.clone().count();
        let partial = format == Format::Template
            && matches!(name, "macros.map" | "superkeys.map")
            && (1..count).contains(&n);
        if (n != count && !partial) || !fields.all(|v| v.parse::<u16>().is_ok()) {
            return Err(format!("unexpected {name} format for the captured Defy export").into());
        }
    }
    Ok(ordered)
}

const PAIRING: &str = "wireless.rf.syncPairing";
const VOLATILE: &str = "wireless.rf.channelHop";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Export,
    Template,
}

struct Entry<'a> {
    name: &'static str,
    data: &'a str,
    expected: Vec<u16>,
    truncates_on_stock: bool,
}

impl<'a> Entry<'a> {
    fn new(name: &'static str, data: &'a str) -> Result<Self> {
        let mut expected = decimal(data).map_err(|_| format!("invalid decimal data for {name}"))?;
        let mut truncates_on_stock = false;
        if matches!(
            name,
            "mouse.speedDelay" | "mouse.accelDelay" | "mouse.wheelDelay" | "qukeys.holdTimeout"
        ) {
            match *expected.as_slice() {
                [value] => truncates_on_stock = value > 255,
                [low, high] if low <= 255 && high <= 255 => expected = vec![low | high << 8],
                _ => return Err(format!("invalid timing bytes for {name}").into()),
            }
        }
        Ok(Self {
            name,
            data,
            expected,
            truncates_on_stock,
        })
    }
}

fn decimal(data: &str) -> Result<Vec<u16>> {
    if !data.bytes().all(|b| b.is_ascii_digit() || b == b' ') {
        return Err("expected decimal fields".into());
    }
    data.split(' ')
        .map(|token| token.parse().map_err(Into::into))
        .collect()
}

fn adapt_tables(json: &mut Value) -> Result<()> {
    for item in json
        .get_mut("backup")
        .and_then(Value::as_array_mut)
        .ok_or("missing command list")?
    {
        let Some(name @ ("palette" | "combos.map")) = item["command"].as_str() else {
            continue;
        };
        let raw = item["data"].as_str().ok_or("missing table data")?;
        let data = bazecor_trim(raw);
        let values = decimal(data).map_err(|_| format!("invalid decimal data for {name}"))?;
        let mut converted = Vec::new();
        match (name, values.len()) {
            ("palette", 48) => {
                if raw.split(' ').filter(|v| !v.is_empty()).count() != 48 {
                    return Err("Bazecor would skip RGB palette conversion".into());
                }
                if values.iter().any(|&v| v > 255) {
                    return Err("invalid RGB intensity".into());
                }
                for &[r, g, b] in values.as_chunks::<3>().0 {
                    let w = r.min(g).min(b);
                    converted.extend([r - w, g - w, b - w, w]);
                }
                println!("Interpreted 48 palette fields as 16 RGB colours and converted to RGBW.");
            }
            ("combos.map", 225) => {
                converted.push(values[0]);
                for &[a, b, c, d, layer, flags, action] in values[1..].as_chunks::<7>().0 {
                    let layer = if layer == 255 { 0 } else { layer };
                    converted.extend([a, b, c, d, 255, 255, layer, flags, action]);
                }
                println!(
                    "Interpreted 225 combo fields as four key records. Any layer becomes layer zero."
                );
            }
            ("palette", 64) | ("combos.map", 289) => continue,
            _ => return Err(format!("unexpected table length for {name}").into()),
        }
        item["data"] = Value::String(
            converted
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    Ok(())
}

fn entries(json: &Value, format: Format) -> Result<Vec<Entry<'_>>> {
    let mut result = Vec::new();
    for (command, value) in checked_entries(json, format)? {
        if format == Format::Template
            && value.is_empty()
            && matches!(
                command,
                "wireless.bluetooth.macs"
                    | "wireless.bluetooth.peer_ids"
                    | "wireless.bluetooth.remove"
                    | "wireless.bluetooth.deviceName"
                    | "wireless.bluetooth.list"
            )
        {
            continue;
        }
        if command == PAIRING {
            continue;
        }
        let name = image::backup_commands()
            .find(|&name| name == command)
            .ok_or("unsupported backup command")?;
        result.push(Entry::new(name, value)?);
    }
    let position = |name| {
        result
            .iter()
            .position(|entry| entry.name == name)
            .ok_or("missing required table")
    };
    let (keys, roles) = (position("keymap.custom")?, position("superkeys.map")?);
    if roles > keys {
        let entry = result.remove(roles);
        result.insert(keys, entry);
    }
    Ok(result)
}

fn command<'a>(focus: &'a mut Focus, line: &str) -> Result<&'a str> {
    for byte in line.bytes() {
        if focus.push(byte).is_some() {
            return Err("unexpected frame boundary".into());
        }
    }
    let reply = focus.push(b'\n').ok_or("missing Focus reply")?;
    std::str::from_utf8(reply)?
        .strip_suffix("\r\n.\r\n")
        .ok_or_else(|| "incomplete reply".into())
}

fn matches_readback(focus: &mut Focus, entry: &Entry<'_>, cold: bool) -> Result<bool> {
    let expected = if cold && entry.name == VOLATILE {
        &[0][..]
    } else {
        &entry.expected
    };
    let reply = command(focus, entry.name)?;
    Ok(reply
        .split_ascii_whitespace()
        .map(|value| value.parse::<u16>().ok())
        .eq(expected.iter().copied().map(Some)))
}

fn check(focus: &mut Focus, entries: &[Entry<'_>], stage: &str, cold: bool) -> Result<()> {
    for entry in entries {
        if !matches_readback(focus, entry, cold)? {
            return Err(format!("{stage} mismatch for {}", entry.name).into());
        }
    }
    Ok(())
}

fn write(focus: &mut Focus, entry: &Entry<'_>) -> Result<()> {
    let line = format!("{} {}", entry.name, entry.data);
    if !command(focus, &line)?.is_empty() {
        return Err(format!("unexpected response for {}", entry.name).into());
    }
    Ok(())
}

fn flush(session: &mut Session<'_>) -> Result<()> {
    session.request_reset();
    for _ in 0..1024 {
        match session.poll(0) {
            Progress::More => (),
            Progress::ResetReady if !session.journal().recovering() => return Ok(()),
            _ => return Err("settings save failed".into()),
        }
    }
    Err("settings save incomplete".into())
}

enum Replay {
    Full,
    Remaining,
    SplitTimings,
}

fn restart(journal: &Journal, entries: &[Entry<'_>], mode: Replay) -> Result<Journal> {
    let mut interrupted = journal.clone();
    let mut session =
        Session::open(&mut interrupted).map_err(|_| "cannot restart interrupted restore")?;
    for entry in entries {
        if matches!(mode, Replay::SplitTimings) && entry.truncates_on_stock {
            let [low, high] = entry.expected[0].to_le_bytes();
            let data = format!("{low} {high}");
            write(session.focus(), &Entry::new(entry.name, &data)?)?;
        } else {
            write(session.focus(), entry)?;
        }
    }
    command(session.focus(), "led.mode 0")?;
    if !matches!(mode, Replay::Remaining) {
        check(session.focus(), entries, "retry readback", false)?;
    }
    flush(&mut session)?;
    Ok(interrupted)
}

fn retry(journal: &Journal, entries: &[Entry<'_>], expected: &[u8; image::SIZE]) -> Result<()> {
    if restart(journal, entries, Replay::Full)?.selected() != expected {
        return Err("retry changed the final saved image".into());
    }
    Ok(())
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CachedRetry {
    live: usize,
    saved: usize,
}

fn cached_retry(
    initial: &Journal,
    entries: &[Entry<'_>],
    expected: &[u8; image::SIZE],
) -> Result<CachedRetry> {
    let mut counts = CachedRetry::default();
    for lost in 0..entries.len() {
        let mut journal = initial.clone();
        let mut session = Session::open(&mut journal).map_err(|_| "cannot open cached restore")?;
        let mut cache = std::collections::HashMap::new();
        for pass in 0..2 {
            for (index, entry) in entries.iter().enumerate() {
                if cache.get(entry.name) == Some(&entry.data) {
                    continue;
                }
                if pass == 1 {
                    return Err("identical setter missed simulated cache".into());
                }
                if index != lost {
                    write(session.focus(), entry)?;
                }
                cache.insert(entry.name, entry.data);
            }
            command(session.focus(), "led.mode 0")?;
        }
        for entry in entries {
            if !matches_readback(session.focus(), entry, false)? {
                counts.live += 1;
                break;
            }
        }
        flush(&mut session)?;
        counts.saved += usize::from(journal.selected() != expected);
        retry(&journal, entries, expected)?;
    }
    Ok(counts)
}

fn cold_boundary(journal: &Journal, selected: &[u8; image::SIZE]) -> Result<()> {
    if journal.selected() != selected {
        return Err("interrupted transaction selected unexpected settings".into());
    }
    let mut copy = journal.clone();
    let mut cold = Session::open(&mut copy).map_err(|_| "interrupted image rejected")?;
    flush(&mut cold)?;
    if copy.selected() != selected {
        return Err("cold recovery changed interrupted settings".into());
    }
    Ok(())
}

fn interrupted_transaction(
    mut journal: Journal,
    entries: &[Entry<'_>],
    expected: &[u8; image::SIZE],
    repeat: bool,
) -> Result<(usize, usize)> {
    let old = *journal.selected();
    let mut session = Session::open(&mut journal).map_err(|_| "cannot start transaction")?;
    for entry in entries {
        write(session.focus(), entry)?;
    }
    command(session.focus(), "led.mode 0")?;
    let mut published = false;
    let mut repairs = 0;
    let cuts = drive_transaction(&mut session, |current, operation, applied| {
        published |= operation == Operation::Publish && applied;
        let selected = if published { expected } else { &old };
        if repeat && current.recovering() {
            repairs += interrupted_repair(current, selected)?;
        } else {
            cold_boundary(current, selected)?;
        }
        if operation == Operation::Publish && !applied {
            retry(current, entries, expected)?;
        }
        Ok(())
    })?;
    if journal.selected() != expected || published != (old != *expected) {
        return Err("transaction did not commit the expected image".into());
    }
    Ok((cuts, repairs))
}

fn interrupted_repair(journal: &Journal, expected: &[u8; image::SIZE]) -> Result<usize> {
    if journal.selected() != expected {
        return Err("repair selected unexpected settings".into());
    }
    let mut copy = journal.clone();
    let mut cold = Session::open(&mut copy).map_err(|_| "cannot start repair")?;
    let cuts = drive_transaction(&mut cold, |current, operation, applied| {
        let retired = operation == Operation::Retire && applied;
        if operation == Operation::Publish || current.recovering() == retired {
            return Err("unexpected marker during repair".into());
        }
        cold_boundary(current, expected)
    })?;
    if copy.selected() != expected || cuts == 0 {
        return Err("repair did not restore the published image".into());
    }
    Ok(cuts)
}

fn drive_transaction(
    session: &mut Session<'_>,
    mut visit: impl FnMut(&Journal, Operation, bool) -> Result<()>,
) -> Result<usize> {
    let (focus, mut controller) = session.split();
    controller.request_reset();
    let mut cases = 0;
    let mut now = 0;
    for _ in 0..1024 {
        let ticket = match controller.poll_transaction(&mut Input::Live(focus), now) {
            Progress::More => continue,
            Progress::Submitted(ticket) => ticket,
            Progress::ResetReady if !controller.journal().recovering() => {
                return Ok(cases);
            }
            _ => return Err("transaction failed".into()),
        };
        let operation = controller
            .pending(ticket)
            .ok_or("missing submitted operation")?
            .operation();
        let mut first = 0;
        loop {
            visit(controller.journal(), operation, first != 0)?;
            cases += 1;
            let mut request = controller
                .pending(ticket)
                .ok_or("missing journal request")?;
            if first == request.units() {
                break;
            }
            let stride = if operation == Operation::Erase { 1 } else { 64 };
            let end = (first + stride).min(request.units());
            if !request.apply(first..end) {
                return Err("invalid journal operation".into());
            }
            first = end;
            now += 1;
        }
        if !controller.complete(now, ticket, Completion::Success) {
            return Err("journal callback rejected".into());
        }
    }
    Err("transaction did not settle".into())
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Restarts {
    retries: usize,
    repaired_resumes: usize,
    lost_before: usize,
    lost_after: usize,
    lost_partial: usize,
    mixed_actions: usize,
    resumed_actions: usize,
    mixed_positions: usize,
    mixed_combos: usize,
    mixed_resumes: usize,
    partial: usize,
    volatile: usize,
}

fn interrupted_restores(
    initial: Journal,
    entries: &[Entry<'_>],
    expected: &[u8; image::SIZE],
) -> Result<Restarts> {
    let before = image::restore(initial.selected()).map_err(|_| "cannot open original bindings")?;
    let after = image::restore(expected).map_err(|_| "cannot open final bindings")?;
    let bindings = |journal: &Journal| -> Result<image::template::Mixed> {
        let saved = journal.selected();
        if saved == initial.selected() || saved == expected {
            return Ok(Default::default());
        }
        let current = image::restore(saved).map_err(|_| "cannot reopen intermediate bindings")?;
        Ok(image::template::mixed_bindings(&before, &current, &after))
    };
    let record_resume = |result: &mut Restarts, journal: &Journal| -> Result<()> {
        if journal.selected() == expected {
            return Ok(());
        }
        retry(journal, entries, expected)?;
        result.repaired_resumes += 1;
        let mixed = bindings(journal)?;
        result.resumed_actions += usize::from(mixed.actions > 0);
        result.mixed_resumes += usize::from(mixed.positions + mixed.combos > 0);
        Ok(())
    };
    let mut saved = initial.clone();
    let mut session = Session::open(&mut saved).map_err(|_| "cannot start interrupted restore")?;
    let mut result = Restarts::default();
    for (index, entry) in entries.iter().enumerate() {
        write(session.focus(), entry)?;
        let now = index as u32 * 2000;
        match session.poll(now) {
            Progress::Wait(1001) | Progress::Idle => (),
            _ => return Err(format!("unexpected save after {}", entry.name).into()),
        }
        let mut published = false;
        let mut polls = 0..512;
        loop {
            polls.next().ok_or("interrupted save did not settle")?;
            let done = match session.poll(now + 1001) {
                Progress::More if published || !session.journal().recovering() => continue,
                Progress::More => false,
                Progress::Idle => true,
                _ => return Err(format!("interrupted save failed after {}", entry.name).into()),
            };
            retry(session.journal(), entries, expected)?;
            result.retries += 1;
            if done {
                break;
            }
            published = true;
        }
        let mixed = bindings(session.journal())?;
        result.mixed_actions += usize::from(mixed.actions > 0);
        result.mixed_positions += usize::from(mixed.positions > 0);
        result.mixed_combos += usize::from(mixed.combos > 0);
        let remaining = &entries[index + 1..];
        let resumed = restart(&initial, remaining, Replay::Remaining)?;
        result.lost_before += usize::from(resumed.selected() != expected);
        record_resume(&mut result, &resumed)?;
        for skipped in 0..=remaining.len() {
            let resumed = restart(session.journal(), &remaining[skipped..], Replay::Remaining)?;
            record_resume(&mut result, &resumed)?;
            let differs = usize::from(resumed.selected() != expected);
            if skipped == 0 {
                result.lost_after += differs;
            } else {
                result.partial += 1;
                result.lost_partial += differs;
            }
        }
        if entry.name == VOLATILE && entry.expected != [0] {
            result.volatile = entries.len() - index;
        }
    }
    if session.journal().selected() != expected {
        return Err("pausing between setters changed the saved image".into());
    }
    Ok(result)
}

fn prepare_tables(
    focus: &mut Focus,
    format: Format,
    entries: &mut [Entry<'_>],
) -> Result<image::template::Supplied> {
    let mut supplied = image::template::Supplied::default();
    for entry in entries {
        match entry.name {
            "macros.map" => supplied.macro_bytes = entry.expected.len(),
            "superkeys.map" => supplied.superkey_words = entry.expected.len(),
            _ => continue,
        }
        if format == Format::Export {
            continue;
        }
        let previous = decimal(command(focus, entry.name)?.trim())?;
        let count = entry.expected.len();
        let tail = previous
            .get(count..)
            .ok_or("template table exceeds device capacity")?;
        if !tail.is_empty() {
            entry.expected.extend_from_slice(tail);
            println!(
                "Template supplies {count} fields of {}. Checking {} retained fields.",
                entry.name,
                tail.len()
            );
        }
    }
    Ok(supplied)
}

fn check_stock_starts(pages: &[u8; image::SIZE], entries: &[Entry<'_>]) -> Result<()> {
    let mut first = image::boot::replay(pages).map_err(|_| "first stock startup model failed")?;
    check(&mut first.focus, entries, "first stock startup", true)?;
    let mut second =
        image::boot::replay(&first.buffer).map_err(|_| "second stock startup model failed")?;
    check(&mut second.focus, entries, "second stock startup", true)?;
    if first.buffer != *pages || second.buffer != first.buffer {
        return Err("stock startup changed the saved image".into());
    }
    Ok(())
}

fn apply(
    journal: &mut Journal,
    data: &[u8],
    repeat: bool,
    format: Format,
) -> Result<image::template::References> {
    let mut json: Value = serde_json::from_slice(data).map_err(|_| "invalid backup JSON")?;
    adapt_tables(&mut json)?;
    let mut entries = entries(&json, format)?;
    for entry in entries.iter().filter(|entry| entry.truncates_on_stock) {
        eprintln!(
            "Stock 2.6.0 truncates {} when sent as one decimal. Use the low byte followed by the high byte.",
            entry.name
        );
    }
    let initial = journal.clone();
    let mut session = Session::open(journal).map_err(|_| "cannot initialise replay")?;
    let tables = prepare_tables(session.focus(), format, &mut entries)?;
    let supplied = entries.len();
    let mut retained = Vec::new();
    for name in image::backup_commands() {
        if !entries.iter().any(|entry| entry.name == name) {
            retained.push((name, command(session.focus(), name)?.trim().to_owned()));
        }
    }
    for entry in &entries {
        write(session.focus(), entry)?;
    }
    command(session.focus(), "led.mode 0")?;
    for (name, data) in &retained {
        entries.push(Entry::new(name, data)?);
    }
    check(session.focus(), &entries, "live readback", false)?;
    flush(&mut session)?;
    let pages = journal.selected();
    let mut cold = image::restore(pages).map_err(|_| "strict cold start failed")?;
    check(&mut cold, &entries, "cold start", true)?;
    let refs = tables.references(&cold);
    if format == Format::Template {
        println!(
            "After cold start, {} keymap positions reach retained macro bytes, {} reach missing macros and {} reference incomplete Superkey records. Counts include nested macros and can overlap.",
            refs.retained_macros, refs.missing_macros, refs.incomplete_superkeys
        );
        println!(
            "Of the configured combos, {} reach retained macro bytes and {} reach missing macros.",
            refs.retained_combo_macros, refs.missing_combo_macros
        );
    }
    use image::template::StockCache;
    match refs.stock_cache {
        StockCache::Fits => (),
        StockCache::RetainedEnd => eprintln!(
            "Macro table termination depends on retained bytes. Supply the complete table including both end markers."
        ),
        StockCache::TooManyOffsets => eprintln!(
            "Macro table exceeds the stock 2.6.0 index capacity. Avoid restoring this table to stock firmware."
        ),
        StockCache::UnverifiedEnd => eprintln!(
            "Could not verify macro table termination. Check instruction encoding and both end markers before restoring."
        ),
    }
    if refs.missing_macros != 0 || refs.missing_combo_macros != 0 {
        eprintln!(
            "Missing macro targets affect {} keymap positions and {} configured combos. Rust skips missing calls. Stock 2.6.0 can play retained instructions or macro zero. Check these bindings before restoring.",
            refs.missing_macros, refs.missing_combo_macros
        );
    }
    check_stock_starts(pages, &entries)?;
    let commands = &entries[..supplied];
    volume::check_restore(initial.selected(), commands, &entries, pages)?;
    println!("Asynchronous two page RAM storage matched all 8192 bytes and the cold readbacks.");
    if commands.iter().any(|entry| entry.truncates_on_stock) {
        let split = restart(&initial, commands, Replay::SplitTimings)?;
        if split.selected() != pages {
            return Err("split timing replay changed the saved image".into());
        }
        println!(
            "The stock split timing form matched the supplied decimal readbacks and saved image in Rust."
        );
    }
    println!("Journal comparison only. The two page writer cannot recover an erased copy.");
    let (cuts, repairs) = interrupted_transaction(initial.clone(), commands, pages, repeat)?;
    if repeat {
        println!("{repairs} repair boundaries checked after a second interruption.");
    }
    println!("{cuts} transaction boundaries checked across the complete restore.");
    let cached = cached_retry(&initial, commands, pages)?;
    println!(
        "With one lost setter and an unchanged Bazecor cache, {} of {supplied} retries differed on direct live readback and {} in saved bytes. Full uncached replay passed.",
        cached.live, cached.saved
    );
    let restarts = interrupted_restores(initial, commands, pages)?;
    println!(
        "{} interrupted restores converged on the same saved image after a full retry.",
        restarts.retries
    );
    println!(
        "Resuming after the last acknowledgement produced a different saved image at {} of {supplied} stops before any save and {} after saving each command.",
        restarts.lost_before, restarts.lost_after
    );
    if restarts.mixed_actions + restarts.resumed_actions > 0 {
        eprintln!(
            "Key actions differed from both starting and final bindings at {} saved stops and after {} resumes. Check the keymap and Superkey tables together.",
            restarts.mixed_actions, restarts.resumed_actions
        );
    }
    if restarts.mixed_positions != 0 || restarts.mixed_combos != 0 {
        eprintln!(
            "After saving each command, {} stops had keymap macro bindings and {} had combo macro bindings that matched neither starting nor final programs. Avoid using these bindings until the restore finishes.",
            restarts.mixed_positions, restarts.mixed_combos
        );
    }
    if restarts.partial > 0 {
        println!(
            "With some earlier commands saved, {} of {} resumes produced a different image.",
            restarts.lost_partial, restarts.partial
        );
    }
    if restarts.mixed_resumes > 0 {
        eprintln!(
            "After resuming from the last acknowledgement, {} of {} completed restores left mixed macro bindings. Replay the entire profile before using the keyboard.",
            restarts.mixed_resumes,
            2 * supplied + restarts.partial
        );
    }
    if restarts.repaired_resumes > 0 {
        println!(
            "A subsequent full replay repaired all {} saved image mismatches after resuming.",
            restarts.repaired_resumes
        );
    }
    if restarts.volatile != 0 {
        println!(
            "{} stops also skipped a volatile setting that needs resending.",
            restarts.volatile
        );
    }
    if restarts.lost_before + restarts.lost_after + restarts.lost_partial + restarts.volatile > 0 {
        println!("After an interruption, replay the whole validated profile in the same order.");
    }
    println!(
        "Offline replay passed for {} settings through a RAM save, cold start and two modelled stock starts.",
        supplied
    );
    if entries[..supplied]
        .iter()
        .any(|entry| entry.name == VOLATILE)
    {
        println!("{VOLATILE} is volatile and resets to zero.");
    }
    let missing: Vec<_> = retained.iter().map(|(name, _)| *name).collect();
    if !missing.is_empty() {
        println!(
            "Verified unchanged settings omitted from the export. Missing {}",
            missing.join(", ")
        );
    }
    Ok(refs)
}

pub fn run(data: &[u8], previous: Option<&[u8]>, repeat: bool, format: Format) -> Result<()> {
    let mut journal = Journal::factory();
    if let Some(previous) = previous {
        println!("Checking previous profile.");
        apply(&mut journal, previous, repeat, Format::Export)?;
        println!("Checking restore over previous profile.");
    }
    apply(&mut journal, data, repeat, format)?;
    println!("Pairing excluded. No device access, identity check or hardware restoration.");
    Ok(())
}

#[cfg(test)]
#[path = "replay/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "replay/integrity.rs"]
mod integrity;

#[path = "replay/compare.rs"]
mod compare;
#[path = "replay/volume.rs"]
mod volume;
pub use compare::{Values, compare, validated_export};
