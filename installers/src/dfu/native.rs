use super::{Bus, Inspection, Layout, Step, Target, program};
use nusb::transfer::{ControlIn, ControlOut, ControlType, Recipient};
use nusb::{Interface, MaybeFuture};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(5);

struct Link<F> {
    interface: Interface,
    progress: F,
}

fn dfu_error(error: nusb::Error) -> String {
    let advice = if cfg!(windows) {
        "Check the STM32 DFU bootloader uses WinUSB. Leave the keyboard HID driver unchanged."
    } else if cfg!(target_os = "linux") {
        "Open Linux setup (udev) in KeyHoarder and install the rules."
    } else {
        "Reconnect the keyboard in DFU mode."
    };
    format!("Cannot access DFU. Close other flashing tools. {advice} {error}")
}

#[cfg(target_os = "android")]
fn identify(_: Layout) -> Result<nusb::Device, String> {
    Err("Use the desktop app for DFU installation.".into())
}

#[cfg(not(target_os = "android"))]
fn identify(layout: Layout) -> Result<nusb::Device, String> {
    use super::descriptors;
    let mut devices = nusb::list_devices()
        .wait()
        .map_err(|e| e.to_string())?
        .filter(|d| (d.vendor_id(), d.product_id()) == layout.loader);
    let device = devices
        .next()
        .ok_or("Put the keyboard into DFU mode and try again.")?;
    if devices.next().is_some() {
        return Err("Connect only one keyboard in DFU mode.".into());
    }
    let device = device.open().wait().map_err(dfu_error)?;
    #[cfg(target_os = "macos")]
    if device.active_configuration().is_err() {
        let mut configs = device.configurations();
        let config = configs.next().ok_or("No USB configuration.")?;
        if configs.next().is_some() || descriptors::map_index(config.as_bytes()).is_none() {
            return Err("Unexpected DFU configuration.".into());
        }
        device
            .set_configuration(config.configuration_value())
            .wait()
            .map_err(dfu_error)?;
    }
    let config = device
        .active_configuration()
        .map_err(|_| "No active DFU configuration.")?;
    let index = descriptors::map_index(config.as_bytes())
        .and_then(std::num::NonZeroU8::new)
        .ok_or("Missing DFU flash map.")?;
    let language = device
        .get_string_descriptor_supported_languages(TIMEOUT)
        .wait()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("No USB descriptor language.")?;
    let map = device
        .get_string_descriptor(index, language, TIMEOUT)
        .wait()
        .map_err(|e| e.to_string())?;
    if !layout.matches(layout.loader, &map) {
        return Err(format!(
            "Unexpected DFU flash map. The loader reported {map:.96}."
        ));
    }
    Ok(device)
}

fn open(layout: Layout) -> Result<Interface, String> {
    identify(layout)?
        .claim_interface(0)
        .wait()
        .map_err(dfu_error)
}

impl<F: FnMut(Step, usize, usize)> Bus for Link<F> {
    async fn read(&mut self, request: u8, value: u16, length: u16) -> Result<Vec<u8>, String> {
        self.interface
            .control_in(
                ControlIn {
                    control_type: ControlType::Class,
                    recipient: Recipient::Interface,
                    request,
                    value,
                    index: 0,
                    length,
                },
                TIMEOUT,
            )
            .wait()
            .map_err(|e| format!("DFU read failed. {e}"))
    }

    async fn write(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String> {
        self.interface
            .control_out(
                ControlOut {
                    control_type: ControlType::Class,
                    recipient: Recipient::Interface,
                    request,
                    value,
                    index: 0,
                    data,
                },
                TIMEOUT,
            )
            .wait()
            .map_err(|e| format!("DFU write failed. {e}"))
    }

    async fn wait(&self, ms: u32) {
        std::thread::sleep(Duration::from_millis(ms.into()));
    }

    fn progress(&mut self, step: Step, done: usize, total: usize) {
        (self.progress)(step, done, total)
    }
}

pub async fn inspect(
    target: Target,
    progress: impl FnMut(Step, usize, usize),
) -> Result<Inspection, String> {
    let layout = Layout::for_target(target)?;
    let mut link = Link {
        interface: open(layout)?,
        progress,
    };
    Inspection::read(&mut link, target).await
}

pub async fn install(
    package: &crate::Package,
    inspection: &Inspection,
    progress: impl FnMut(Step, usize, usize),
) -> Result<(), String> {
    let image = super::image(package, inspection.target)?;
    let mut link = Link {
        interface: open(Layout::for_target(inspection.target)?)?,
        progress,
    };
    program(&mut link, inspection, image).await
}

#[test]
#[ignore = "requires a Voyager in DFU mode"]
fn attached_voyager_descriptors_only() {
    let t = crate::targets()
        .find(|t| t.keyboard.model == "voyager-classic")
        .unwrap();
    identify(Layout::for_target(t).unwrap()).unwrap();
}

#[test]
#[ignore = "requires a Moonlander revision A in DFU mode"]
fn attached_moonlander_inspection_only() {
    let target = crate::targets()
        .find(|t| t.keyboard.model == "moonlander")
        .unwrap();
    let inspection = embassy_futures::block_on(inspect(target, |step, _, _| {
        assert_eq!(step, Step::Identify);
    }))
    .unwrap();
    assert_eq!(inspection.pages.len(), 128);
}
