//! WebUSB fallback for browsers without WebHID.
use super::{message, navigator};
use config_protocol::{BULK_INTERFACE, REPORT};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    UsbDevice, UsbDeviceFilter, UsbDeviceRequestOptions, UsbDirection, UsbEndpointType,
    UsbTransferStatus,
};

#[derive(Clone, PartialEq)]
pub(super) struct Bulk {
    pub device: UsbDevice,
    configuration: u8,
    interface: u8,
    input: u8,
    output: u8,
}

impl Bulk {
    fn identify(device: UsbDevice) -> Option<Self> {
        keyboards::find_usb((device.vendor_id(), device.product_id()))?;
        let mut found = None;
        for configuration in device.configurations().iter() {
            for interface in configuration.interfaces().iter() {
                let alt = interface.alternate();
                if (
                    alt.interface_class(),
                    alt.interface_subclass(),
                    alt.interface_protocol(),
                ) != BULK_INTERFACE
                {
                    continue;
                }
                let endpoints = alt.endpoints();
                if found.is_some() || alt.alternate_setting() != 0 || endpoints.length() != 2 {
                    return None;
                }
                let endpoint = |direction| {
                    endpoints
                        .iter()
                        .find(|ep| {
                            ep.direction() == direction
                                && ep.type_() == UsbEndpointType::Bulk
                                && ep.packet_size() == REPORT as u32
                                && (1..=15).contains(&ep.endpoint_number())
                        })
                        .map(|ep| ep.endpoint_number())
                };
                found = Some(Self {
                    device: device.clone(),
                    configuration: configuration.configuration_value(),
                    interface: interface.interface_number(),
                    input: endpoint(UsbDirection::In)?,
                    output: endpoint(UsbDirection::Out)?,
                });
            }
        }
        found
    }

    pub async fn choose(target: Option<(u16, u16)>) -> Result<Self, String> {
        let usb = navigator().ok_or("USB unavailable.")?.usb();
        let filters: Vec<_> = keyboards::ALL
            .iter()
            .filter(|board| {
                !board.firmware.is_empty()
                    && target.is_none_or(|id| id == (board.usb_vendor, board.usb_product))
            })
            .map(|board| {
                let filter = UsbDeviceFilter::new();
                filter.set_vendor_id(board.usb_vendor);
                filter.set_product_id(board.usb_product);
                filter
            })
            .collect();
        if filters.is_empty() {
            return Err("This keyboard is not supported.".into());
        }
        let device = JsFuture::from(usb.request_device(&UsbDeviceRequestOptions::new(&filters)))
            .await
            .map_err(|error| {
                if error.dyn_ref::<web_sys::DomException>().is_some_and(|e| e.name() == "NotFoundError") {
                    "No keyboard selected. If the list is empty, check USB host mode, cable and power.".into()
                } else {
                    message(error)
                }
            })?;
        let id = (device.vendor_id(), device.product_id());
        let board = keyboards::find_usb(id).ok_or("Unsupported USB keyboard.")?;
        if target.is_some_and(|expected| id != expected) {
            return Err("Choose the keyboard used for installation.".into());
        }
        Self::identify(device).ok_or_else(|| {
            format!("{} has no compatible WebUSB interface. Install the latest KeyHoarder firmware on a computer.", board.name)
        })
    }

    pub async fn granted() -> Result<Vec<Self>, String> {
        let usb = navigator().ok_or("USB unavailable.")?.usb();
        let known = JsFuture::from(usb.get_devices()).await.map_err(message)?;
        Ok(known.iter().filter_map(Self::identify).collect())
    }

    pub async fn open(&self) -> Result<(), String> {
        let device = &self.device;
        if device.opened() {
            return Err("This keyboard is already connected.".into());
        }
        JsFuture::from(device.open()).await.map_err(message)?;
        let claim = async {
            if device.configuration().map(|c| c.configuration_value()) != Some(self.configuration) {
                JsFuture::from(device.select_configuration(self.configuration)).await?;
            }
            JsFuture::from(device.claim_interface(self.interface)).await?;
            Ok(())
        }
        .await;
        if claim.is_err() {
            let _ = JsFuture::from(device.close()).await;
        }
        claim.map_err(message)
    }

    pub async fn read(&self) -> Result<[u8; REPORT], String> {
        let result = JsFuture::from(self.device.transfer_in(self.input, REPORT as u32))
            .await
            .map_err(message)?;
        if result.status() != UsbTransferStatus::Ok {
            return Err("USB read failed.".into());
        }
        let data = result
            .data()
            .filter(|d| d.byte_length() == REPORT)
            .ok_or("Incomplete USB reply.")?;
        Ok(std::array::from_fn(|i| data.get_uint8(i)))
    }

    pub async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let transfer = self
            .device
            .transfer_out_with_u8_slice(self.output, bytes)
            .map_err(message)?;
        let result = JsFuture::from(transfer).await.map_err(message)?;
        if result.status() != UsbTransferStatus::Ok || result.bytes_written() != bytes.len() as u32
        {
            return Err("USB write failed.".into());
        }
        Ok(())
    }
}
