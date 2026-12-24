use super::*;

pub(super) fn read(device: &str) -> Result<()> {
    let mut client = open(device)?;
    require_defy(&mut client)?;
    let request = Request::Diagnostics(config_protocol::Diagnostic::Dock);
    let counts: [u8; 12] = client.call(&request, |response| match response {
        Response::Table(data) => data.try_into().ok(),
        _ => None,
    })?;
    for (side, [joins, requests, status, menu, normal, early]) in
        ["Left", "Right"].into_iter().zip(counts.as_chunks::<6>().0)
    {
        println!(
            "{side} joins {joins}, status or mode requests {requests}, status replies {status}, menu modes {menu}, normal modes {normal}, early menu presses {early}"
        );
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct Links {
    usb: bool,
    bluetooth: Option<std::path::PathBuf>,
}

fn links(name: &str) -> Result<Links> {
    let mut links = Links {
        usb: false,
        bluetooth: None,
    };
    for path in hidraw::devices()? {
        if hidraw::usb_id(&path) == Some((0x35ef, 0x12)) {
            links.usb = true;
        } else if hidraw::bluetooth_name(&path).as_deref() == Some(name)
            && links.bluetooth.replace(path).is_some()
        {
            return Err("multiple matching Bluetooth keyboards".into());
        }
    }
    Ok(links)
}

pub(super) fn watch(slot: &str) -> Result<()> {
    if !matches!(slot, "1" | "2" | "3" | "4" | "5") {
        return Err(USAGE.into());
    }
    let name = format!("Dygma Defy {slot}");
    let start = Instant::now();
    let mut previous = None;
    let mut sample = None;
    println!("Watching for {name} for three minutes. Keep the Configurator closed.");
    while start.elapsed() < Duration::from_secs(180) {
        let now = start.elapsed();
        let current = links(&name)?;
        if previous.as_ref() != Some(&current) {
            println!(
                "{now:.1?} USB present {}, Bluetooth HID present {}",
                current.usb,
                current.bluetooth.is_some()
            );
            if previous.as_ref().and_then(|p: &Links| p.bluetooth.as_ref())
                != current.bluetooth.as_ref()
            {
                sample = current
                    .bluetooth
                    .as_ref()
                    .map(|_| now + Duration::from_secs(2));
            }
            previous = Some(current);
        }
        if sample.is_some_and(|at| now >= at)
            && let Some(path) = previous.as_ref().and_then(|p| p.bluetooth.as_ref())
        {
            sample = None;
            match read(path.to_str().ok_or(USAGE)?) {
                Ok(()) => println!("{now:.1?} Dock counters received"),
                Err(error) => eprintln!("{now:.1?} Dock counters unavailable ({error})"),
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

#[test]
fn invalid_slots_do_not_start_a_watch() {
    for slot in ["0", "6", "01", "", "Defy"] {
        assert!(watch(slot).is_err());
    }
}
