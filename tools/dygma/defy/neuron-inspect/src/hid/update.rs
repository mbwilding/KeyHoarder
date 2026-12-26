use super::*;
use crate::enumeration::Watch;
use dygma_half_loader::update::{
    PRODUCT,
    client::{self, Blocking},
};
use neuron_inspect::sha256_hex;

pub(super) fn run(args: &[&str]) -> Result<()> {
    let [scanner, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let scanner = fs::read(scanner)?;
    dygma_half_loader::Image::parse(&scanner).map_err(|_| "Invalid scanner image")?;
    let digest = sha256_hex(&scanner);
    println!("Update right, then left. Skip matching scanners. Scanner SHA256 {digest}.");
    let ["--device", device, "--backup", backup, "--write", confirmed] = rest else {
        if rest.is_empty() {
            println!("Offline preview. No USB access.");
            return Ok(());
        }
        return Err(USAGE.into());
    };
    if *confirmed != digest {
        return Err("Expected the exact digest of the scanner image".into());
    }

    let watch = Watch::hid(Path::new(device))?;
    let mut client = open(device)?;
    require_defy(&mut client)?;
    if !matches!(client.save_status()?, SaveState::Loaded | SaveState::Saved) {
        return Err("Save or discard edits before updating the Defy".into());
    }
    let before = record(&read_model(&mut client)?)?;
    let mut file = private_file(Path::new(backup))?;
    file.write_all(&before)?;
    file.sync_all()?;
    if fs::read(backup)? != before || Watch::hid(Path::new(device))? != watch {
        return Err("Backup or Defy identity changed".into());
    }
    enter(&mut client, Entry::Update)?;
    let started = Instant::now();
    drop(client);
    let path = watch.wait_for_serial(Some(PRODUCT))?;
    let mut port = serialport::new(&path, 115200)
        .timeout(Duration::from_secs(90))
        .open()?;
    if watch.wait_for_serial(Some(PRODUCT))? != path {
        return Err("Defy update port changed".into());
    }
    embassy_futures::block_on(client::run(
        &mut Blocking(port.as_mut()),
        &scanner,
        |side, step| println!("{side:?} {step:?}"),
    ))
    .map_err(|e| match e.incomplete {
        Some(side) => format!("{} Update the {side:?} half again.", e.reason),
        None => e.reason,
    })?;
    println!("Both halves verified in {:.2?}.", started.elapsed());
    drop(port);
    let path = watch.wait_for_hid(30)?;
    let mut client = open(path.to_str().ok_or(USAGE)?)?;
    require_defy(&mut client)?;
    if client.save_status()? != SaveState::Loaded || record(&read_model(&mut client)?)? != before {
        return Err("Defy settings differ from the backup after restart".into());
    }
    println!(
        "Defy returned in {:.2?} with {} matching settings bytes.",
        started.elapsed(),
        before.len()
    );
    Ok(())
}
