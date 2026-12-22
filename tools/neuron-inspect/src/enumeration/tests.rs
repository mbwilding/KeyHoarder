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

fn embassy(port: &Path) -> Result<()> {
    let mut embassy = usb::DEVICE[..18].to_vec();
    let mut config = usb::DEVICE[18..].to_vec();
    config[2] = 108;
    config[86] = 0x10;
    config.splice(75..75, [8, 11, 2, 1, 3, 0, 0, 0]);
    embassy.extend(config);
    fs::write(port.join("descriptors"), &embassy)?;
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
    embassy(port)?;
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

#[test]
fn entry_requires_matching_application_and_fresh_bound_loader() -> Result<()> {
    let fixture = Fixture::new("entry")?;
    let port = fixture.0.join("1-2");
    let iface = port.join("1-2:1.0");
    application(&port)?;
    assert!(Watch::from_application(&iface, "ttyACM7", Profile::Embassy).is_err());
    assert!(Watch::from_application(&iface, "ttyACM3", Profile::Stock).is_err());
    let watch = Watch::from_application(&iface, "ttyACM7", Profile::Stock)?;
    embassy(&port)?;
    let rust = Watch::from_application(&iface, "ttyACM7", Profile::Embassy)?;
    assert!(Watch::from_application(&iface, "ttyACM7", Profile::Stock).is_err());
    assert!(watch.loader()?.is_none());
    fs::write(port.join("descriptors"), usb::N2_CAPTURE)?;
    fs::write(port.join("idProduct"), "0013")?;
    fs::write(port.join("serial"), usb::N2_PLACEHOLDER)?;
    assert!(watch.loader()?.is_none());
    fs::write(port.join("devnum"), "5")?;
    fs::remove_dir_all(iface.join("tty"))?;
    assert!(watch.loader()?.is_none());
    fs::create_dir_all(iface.join("tty/ttyACM9"))?;
    assert!(rust.loader()?.is_some());
    let mut calls = 0;
    assert!(
        stable(
            || watch.loader(),
            || {
                calls += 1;
                calls < 3
            }
        )
        .is_some()
    );
    assert_eq!(calls, 1);
    fs::write(port.join("serial"), "different")?;
    assert!(watch.loader()?.is_none());
    fs::write(port.join("serial"), "synthetic")?;
    assert!(watch.loader()?.is_some());
    fs::write(port.join("descriptors"), usb::DEVICE)?;
    assert!(watch.loader()?.is_none());
    Ok(())
}

#[test]
fn guard_requires_the_exact_loader_and_bound_tty() -> Result<()> {
    let fixture = Fixture::new("guard")?;
    let port = fixture.0.join("1-2");
    let iface = port.join("1-2:1.0");
    let capture = || Watch::guarded_interface(&iface, "ttyACM0");
    assert!(capture().is_err());
    for (name, value) in [
        ("bInterfaceNumber", "00"),
        ("bInterfaceClass", "02"),
        ("bInterfaceSubClass", "02"),
    ] {
        fs::write(iface.join(name), value)?;
    }
    let before = capture()?;
    assert!(Watch::guarded_interface(&iface, "ttyACM9").is_err());
    fs::write(port.join("devnum"), "4")?;
    assert!(capture()? != before);
    fs::write(port.join("serial"), "other")?;
    assert!(capture().is_err());
    fs::write(port.join("serial"), usb::N2_PLACEHOLDER)?;
    fs::write(port.join("descriptors"), usb::DEVICE)?;
    assert!(capture().is_err());
    Ok(())
}

#[test]
fn rust_builds_with_the_configuration_interface_match_the_embassy_profile() {
    let mut bytes = usb::DEVICE.to_vec();
    bytes[18 + 2] = 148;
    bytes[18 + 4] = 4;
    bytes[18 + 86] = 0x10;
    bytes.splice(18 + 75..18 + 75, [8, 11, 2, 1, 3, 0, 0, 0]);
    let report = config_protocol::REPORT_DESCRIPTOR.len() as u8;
    bytes.extend_from_slice(&[8, 11, 3, 1, 3, 0, 0, 0, 9, 4, 3, 0, 2, 3, 0, 0, 0]);
    bytes.extend_from_slice(&[9, 33, 16, 1, 0, 1, 34, report, 0]);
    bytes.extend_from_slice(&[7, 5, 0x84, 3, 64, 0, 1, 7, 5, 0x02, 3, 64, 0, 1]);
    assert_eq!(profile(&bytes), Some(Profile::Embassy));
    bytes.pop();
    assert_eq!(profile(&bytes), None);
}

fn hid_application(port: &Path) -> Result<()> {
    for (iface, number, report) in [
        ("1-2:1.0", "00", usb::KEYBOARD),
        ("1-2:1.1", "01", usb::CONFIGURATION),
    ] {
        let dir = port.join(iface);
        fs::create_dir_all(dir.join("hid"))?;
        fs::write(dir.join("bInterfaceNumber"), number)?;
        fs::write(dir.join("bInterfaceClass"), "03")?;
        fs::write(dir.join("hid/report_descriptor"), report)?;
    }
    fs::write(port.join("descriptors"), usb::rust_descriptors())?;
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

#[test]
fn radio_return_needs_a_fresh_instance_of_the_same_configuration_interface() -> Result<()> {
    let fixture = Fixture::new("radio-return")?;
    let port = fixture.0.join("1-2");
    fs::remove_dir_all(&port)?;
    hid_application(&port)?;
    let device = port.join("1-2:1.1/hid");
    let watch = Watch::from_hid(&device)?;
    assert!(!watch.returned(&Watch::from_hid(&device)?));
    assert!(Watch::from_hid(&port.join("1-2:1.0/hid")).is_err());
    fs::write(port.join("devnum"), "5")?;
    assert!(watch.returned(&Watch::from_hid(&device)?));
    fs::write(port.join("serial"), "different")?;
    assert!(!watch.returned(&Watch::from_hid(&device)?));
    fs::write(port.join("serial"), "")?;
    assert!(Watch::from_hid(&device).is_err());
    Ok(())
}

#[test]
fn the_hid_application_has_two_reports_and_no_cdc() -> Result<()> {
    let fixture = Fixture::new("hid")?;
    let watch = fixture.watch()?;
    let port = &watch.port;
    fs::remove_dir_all(port)?;
    hid_application(port)?;
    assert_eq!(observe(&watch), Some(Profile::Hid));
    assert!(watch.report(Profile::Stock).contains("Unexpected"));
    let report = port.join("1-2:1.1/hid/report_descriptor");
    fs::write(&report, usb::HID)?;
    assert_eq!(observe(&watch), None);
    fs::write(&report, usb::CONFIGURATION)?;
    fs::write(port.join("1-2:1.0/bInterfaceSubClass"), "02")?;
    fs::write(port.join("1-2:1.0/bInterfaceClass"), "02")?;
    fs::create_dir_all(port.join("1-2:1.0/tty/ttyACM2"))?;
    assert_eq!(observe(&watch), None);
    fs::remove_dir_all(port.join("1-2:1.0/tty"))?;
    assert_eq!(observe(&watch), Some(Profile::Hid));
    let mut bytes = usb::rust_descriptors();
    bytes[18 + 33] = 201;
    assert_eq!(profile(&bytes), None);
    assert!(Watch::application("/dev/ttyACM0", Profile::Hid).is_err());
    Ok(())
}

#[test]
fn capture_extends_the_wait_but_does_not_confirm_hid() -> Result<()> {
    let fixture = Fixture::new("capture")?;
    let watch = fixture.watch()?;
    let port = &watch.port;
    fs::write(
        port.join("product"),
        defy_half_loader::backup::protocol::PRODUCT,
    )?;
    assert!(!watch.capturing()?);
    fs::write(port.join("idProduct"), "0012")?;
    assert!(!watch.capturing()?);
    fs::write(port.join("devnum"), "4")?;
    assert!(watch.capturing()?);
    assert_eq!(observe(&watch), None);
    fs::write(port.join("product"), "Dygma Defy")?;
    assert!(!watch.capturing()?);
    Ok(())
}

#[test]
fn update_port_must_be_new_and_have_the_right_product_and_one_tty() -> Result<()> {
    let fixture = Fixture::new("update")?;
    let watch = fixture.watch()?;
    let port = &watch.port;
    let iface = port.join("1-2:1.0");
    for (name, value) in [
        ("bInterfaceNumber", "00"),
        ("bInterfaceClass", "02"),
        ("bInterfaceSubClass", "02"),
    ] {
        fs::write(iface.join(name), value)?;
    }
    let name = defy_half_loader::rescue::UPDATE_PRODUCT;
    fs::write(port.join("idProduct"), "0012")?;
    fs::write(port.join("product"), name)?;
    let get = || watch.serial_path(Some(name));
    assert_eq!(get()?, None);
    fs::write(port.join("devnum"), "4")?;
    assert_eq!(get()?, Some((4, "/dev/ttyACM0".into())));
    assert_eq!(watch.serial_path(None)?, None);
    assert_eq!(watch.serial_path(Some("Defy right recovery"))?, None);
    fs::create_dir(iface.join("tty/ttyACM1"))?;
    assert!(get().is_err());
    Ok(())
}
