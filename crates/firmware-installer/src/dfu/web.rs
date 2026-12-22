use super::{Backup, Bus, Layout, Step, Target, program, validate};
use crate::web::{deadline, sleep};
use js_sys::{Array, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    UsbControlTransferParameters, UsbDevice, UsbDeviceFilter, UsbDeviceRequestOptions,
    UsbInTransferResult, UsbOutTransferResult, UsbRecipient, UsbRequestType, UsbTransferStatus,
};

pub fn supported() -> bool {
    web_sys::window()
        .is_some_and(|w| Reflect::has(&w.navigator(), &JsValue::from_str("usb")).unwrap_or(false))
}

struct Link<F> {
    device: UsbDevice,
    progress: F,
}

fn setup(request: u8, value: u16) -> UsbControlTransferParameters {
    UsbControlTransferParameters::new(
        0,
        UsbRecipient::Interface,
        request,
        UsbRequestType::Class,
        value,
    )
}

async fn transfer<T: JsCast>(promise: &Promise<T>) -> Result<T, String> {
    JsFuture::from(Promise::race(&Array::of2(promise, &deadline(5_000))))
        .await
        .map(JsCast::unchecked_into)
        .map_err(|_| "USB transfer failed or timed out.".into())
}

impl<F: FnMut(Step, usize, usize)> Bus for Link<F> {
    async fn read(&mut self, request: u8, value: u16, len: u16) -> Result<Vec<u8>, String> {
        let result: UsbInTransferResult =
            transfer(&self.device.control_transfer_in(&setup(request, value), len)).await?;
        if result.status() != UsbTransferStatus::Ok {
            return Err("DFU read refused.".into());
        }
        let data = result.data().ok_or("Empty USB reply.")?;
        Ok((0..data.byte_length()).map(|i| data.get_uint8(i)).collect())
    }
    async fn write(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String> {
        let result: UsbOutTransferResult = transfer(
            &self
                .device
                .control_transfer_out_with_u8_slice(&setup(request, value), data)
                .map_err(|_| "Invalid USB request.")?,
        )
        .await?;
        if result.status() != UsbTransferStatus::Ok || result.bytes_written() as usize != data.len()
        {
            return Err("DFU did not accept all bytes.".into());
        }
        Ok(())
    }
    async fn wait(&self, ms: u32) {
        let _ = JsFuture::from(sleep(ms as i32)).await;
    }
    fn progress(&mut self, step: Step, done: usize, total: usize) {
        (self.progress)(step, done, total)
    }
}

async fn open(target: Target, choose: bool) -> Result<UsbDevice, String> {
    let layout = Layout::for_target(target)?;
    let usb = web_sys::window()
        .ok_or("No browser window.")?
        .navigator()
        .usb();
    let (vendor, product) = layout.loader;
    let picked = if choose {
        let filter = UsbDeviceFilter::new();
        filter.set_vendor_id(vendor);
        filter.set_product_id(product);
        Some(
            JsFuture::from(usb.request_device(&UsbDeviceRequestOptions::new(&[filter])))
                .await
                .map_err(|_| "No DFU device was chosen.")?,
        )
    } else {
        None
    };
    let devices = JsFuture::from(usb.get_devices())
        .await
        .map_err(|_| "Cannot check USB devices.")?;
    let mut matching = devices
        .iter()
        .filter(|d| (d.vendor_id(), d.product_id()) == layout.loader);
    let device = matching
        .next()
        .ok_or("The expected DFU loader is missing.")?;
    if matching.next().is_some() || picked.is_some_and(|d| d != device) || device.opened() {
        return Err(
            "Connect only the selected keyboard in DFU mode and close other flashing tools.".into(),
        );
    }
    JsFuture::from(device.open())
        .await
        .map_err(|_| "Could not open the DFU device.")?;
    let result = async {
        if device.configuration().is_none() {
            JsFuture::from(device.select_configuration(1))
                .await
                .map_err(|_| "USB configuration failed.")?;
        }
        let config = device.configuration().ok_or("Missing USB configuration.")?;
        let interface = config
            .interfaces()
            .iter()
            .find(|i| i.interface_number() == 0)
            .ok_or("Missing DFU interface.")?;
        let alt = interface.alternate();
        if (
            alt.alternate_setting(),
            alt.interface_class(),
            alt.interface_subclass(),
            alt.interface_protocol(),
        ) != (0, 0xfe, 1, 2)
            || !layout.matches(
                (device.vendor_id(), device.product_id()),
                &alt.interface_name().unwrap_or_default(),
            )
        {
            return Err(
                "This loader does not expose the expected internal flash layout.".to_string(),
            );
        }
        JsFuture::from(device.claim_interface(0))
            .await
            .map_err(|_| "Cannot claim DFU. Check USB access and close other tools.")?;
        Ok(())
    }
    .await;
    if let Err(e) = result {
        let _ = JsFuture::from(device.close()).await;
        return Err(e);
    }
    Ok(device)
}

pub async fn backup(
    target: Target,
    progress: impl FnMut(Step, usize, usize),
) -> Result<Backup, String> {
    validate(target, target.image()?)?;
    let layout = Layout::for_target(target)?;
    let mut link = Link {
        device: open(target, true).await?,
        progress,
    };
    let result = link.snapshot(layout, Step::Backup).await;
    let _ = JsFuture::from(link.device.close()).await;
    Backup::check(target, result?)
}

pub async fn install(
    backup: &Backup,
    progress: impl FnMut(Step, usize, usize),
) -> Result<(), String> {
    let image = backup.target.image()?;
    let mut link = Link {
        device: open(backup.target, false).await?,
        progress,
    };
    let result = program(&mut link, backup, image).await;
    let _ = JsFuture::from(link.device.close()).await;
    result
}
