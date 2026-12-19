use super::*;

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Result<Self> {
        let root = std::env::temp_dir().join(format!("neuron-{name}-{}", std::process::id()));
        fs::create_dir(&root)?;
        let fixture = Self(root);
        let port = fixture.0.join("1-2");
        fs::create_dir_all(port.join("1-2:1.0/tty/ttyACM0"))?;
        for (attr, value) in [
            ("devnum", "3"),
            ("idVendor", "35ef"),
            ("idProduct", "0013"),
            ("serial", usb::N2_PLACEHOLDER),
        ] {
            fs::write(port.join(attr), value)?;
        }
        fs::write(port.join("descriptors"), usb::N2_CAPTURE)?;
        Ok(fixture)
    }

    fn watch(&self) -> Result<Watch> {
        Watch::from_interface(&self.0.join("1-2/1-2:1.0"))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn application(port: &Path) -> Result<()> {
    let cdc = port.join("1-2:1.0");
    let hid = port.join("1-2:1.2");
    fs::create_dir_all(cdc.join("tty/ttyACM7"))?;
    fs::create_dir_all(hid.join("hid"))?;
    fs::write(cdc.join("bInterfaceNumber"), "00")?;
    fs::write(cdc.join("bInterfaceClass"), "02")?;
    fs::write(cdc.join("bInterfaceSubClass"), "02")?;
    fs::write(hid.join("bInterfaceNumber"), "02")?;
    fs::write(hid.join("hid/report_descriptor"), usb::HID)?;
    fs::write(port.join("descriptors"), usb::DEVICE)?;
    for (attr, value) in [
        ("devnum", "4"),
        ("idVendor", "35ef"),
        ("idProduct", "0012"),
        ("serial", "synthetic"),
    ] {
        fs::write(port.join(attr), value)?;
    }
    Ok(())
}

fn observe(watch: &Watch) -> Option<Profile> {
    let mut polls = 0;
    watch.observe(|| {
        polls += 1;
        polls < 3
    })
}

#[test]
fn waits_for_stable_interfaces_on_the_same_port() -> Result<()> {
    let fixture = Fixture::new("enumeration")?;
    let watch = fixture.watch()?;
    let port = &watch.port;
    application(&fixture.0.join("1-3"))?;
    assert_eq!(observe(&watch), None);
    fs::remove_dir_all(port)?;
    let report = port.join("1-2:1.2/hid/report_descriptor");
    let tty = port.join("1-2:1.0/tty/ttyACM7");
    let mut step = 0;
    let found = watch.observe(|| {
        step += 1;
        match step {
            1 => {
                application(port).unwrap();
                fs::remove_dir(&tty).unwrap();
                fs::write(&report, []).unwrap();
            }
            2 => fs::create_dir(&tty).unwrap(),
            3 => fs::write(&report, usb::HID).unwrap(),
            4 => fs::write(port.join("devnum"), "5").unwrap(),
            5 => {}
            _ => return false,
        }
        true
    });
    assert_eq!(step, 5);
    assert_eq!(found, Some(Profile::Stock));
    assert!(watch.report(Profile::Embassy).contains("Unexpected"));
    let mut embassy = usb::DEVICE[..18].to_vec();
    let mut config = usb::DEVICE[18..].to_vec();
    config[2] = 108;
    config[86] = 0x10;
    config.splice(75..75, [8, 11, 2, 1, 3, 0, 0, 0]);
    embassy.extend(config);
    fs::write(port.join("descriptors"), &embassy)?;
    assert_eq!(observe(&watch), Some(Profile::Embassy));
    let result = crate::flash_tests::interrupted_start(3, || watch.report(Profile::Embassy));
    assert!(result.contains("expected Embassy"));
    assert!(result.contains("No retry attempted"));
    Ok(())
}

#[test]
fn rejects_stale_conflicting_or_incomplete_evidence() -> Result<()> {
    let fixture = Fixture::new("conflict")?;
    let port = fixture.0.join("1-2");
    fs::write(port.join("descriptors"), usb::DEVICE)?;
    assert!(fixture.watch().is_err());
    fs::write(port.join("serial"), "synthetic")?;
    fs::write(port.join("descriptors"), usb::N2_CAPTURE)?;
    let watch = fixture.watch()?;
    application(&port)?;
    assert!(fixture.watch().is_err());
    assert_eq!(observe(&watch), Some(Profile::Stock));
    for (attr, value) in [
        ("devnum", "3"),
        ("idVendor", "1234"),
        ("idProduct", "0013"),
        ("serial", "other"),
        ("serial", ""),
        ("descriptors", "short"),
        ("1-2:1.0/bInterfaceClass", "ff"),
        ("1-2:1.2/hid/report_descriptor", "wrong"),
    ] {
        let path = port.join(attr);
        let saved = fs::read(&path)?;
        fs::write(&path, value)?;
        assert_eq!(observe(&watch), None, "{attr}");
        fs::write(path, saved)?;
    }
    Ok(())
}
