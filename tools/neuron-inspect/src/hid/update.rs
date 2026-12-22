use super::*;
use crate::{enumeration::Watch, guarded};
use defy_half_loader::rescue::{UPDATE_PRODUCT, client::Update};
use neuron_inspect::sha256_hex;

fn controller(files: &[&str]) -> Vec<OsString> {
    std::iter::once("--guarded-radio-trial")
        .chain(files.iter().copied())
        .map(OsString::from)
        .collect()
}

pub(super) fn run(args: &[&str]) -> Result<()> {
    let [stock, scanner, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let stock = fs::read(stock)?;
    let scanner = fs::read(scanner)?;
    let update = Update::new(&stock, &scanner)?;
    let digest = sha256_hex(&scanner);
    println!("Verify right, then left. Skip matching scanners. Scanner SHA256 {digest}.");
    let (mut install, rest) = match rest {
        ["--controller", release, radio, elf, tail @ ..] => {
            let files = controller(&[release, radio, elf]);
            guarded::run(&files)?;
            (files, tail)
        }
        _ => (Vec::new(), rest),
    };
    if rest.is_empty() {
        println!("Offline preview. No USB access.");
        return Ok(());
    }
    let [
        "--device",
        device,
        "--backup",
        backup,
        "--write",
        hashes @ ..,
    ] = rest
    else {
        return Err(USAGE.into());
    };
    let controller = !install.is_empty();
    let application = guarded::Mode::RadioTrial.digest();
    if !confirmed(hashes, &digest, controller.then_some(application)) {
        return Err("Expected the exact digest of each selected image".into());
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
    let path = watch.wait_for_serial(Some(UPDATE_PRODUCT))?;
    let mut port = serialport::new(&path, 115200)
        .timeout(Duration::from_secs(15))
        .open()?;
    if watch.wait_for_serial(Some(UPDATE_PRODUCT))? != path {
        return Err("Defy update port changed".into());
    }
    let scanners = Instant::now();
    update.run(&mut port, controller)?;
    println!(
        "Right and left scanner contents verified in {:.2?}.",
        scanners.elapsed()
    );
    if controller {
        let neuron = Instant::now();
        let path = watch.wait_for_serial(None)?;
        let loader = Watch::guarded(&path)?;
        install.extend(["--write", &path, application].map(OsString::from));
        guarded::run_on(&install, Some(&loader))?;
        println!(
            "Neuron loader entry through start took {:.2?}.",
            neuron.elapsed()
        );
    }
    drop(port);
    let path = watch.wait_for_hid(30)?;
    let reconnected = started.elapsed();
    let mut client = open(path.to_str().ok_or(USAGE)?)?;
    require_defy(&mut client)?;
    if client.save_status()? != SaveState::Loaded || record(&read_model(&mut client)?)? != before {
        return Err("Defy settings differ from the backup after restart".into());
    }
    println!(
        "Defy returned in {reconnected:.2?} with {} matching settings bytes.",
        before.len()
    );
    Ok(())
}

fn confirmed(hashes: &[&str], scanner: &str, controller: Option<&str>) -> bool {
    match controller {
        Some(app) => hashes == [scanner, app],
        None => hashes == [scanner],
    }
}

#[test]
fn update_requires_the_exact_images_in_order() {
    assert!(confirmed(&["a"], "a", None));
    assert!(confirmed(&["a", "b"], "a", Some("b")));
    assert!(!confirmed(&["a", "b"], "a", None));
    assert!(!confirmed(&["b", "a"], "a", Some("b")));
    assert!(!confirmed(&["a"], "a", Some("b")));
    assert!(!confirmed(&[], "a", None));
}
