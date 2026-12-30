use super::{message, navigator};
use js_sys::{Array, Reflect};
use std::cell::RefCell;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{HidDevice, HidDeviceFilter, HidDeviceRequestOptions, HidInputReportEvent};

use config_client::gatt_uuid;
use config_protocol::{BLE_REPORT, gatt};
use web_sys::{
    BluetoothDevice, BluetoothLeScanFilterInit, BluetoothRemoteGattCharacteristic,
    RequestDeviceOptions,
};

pub(super) struct Reports {
    _listener: DeviceChange,
    _disconnect: Option<DeviceChange>,
    channel: Option<BluetoothRemoteGattCharacteristic>,
}

type DeviceChange = Closure<dyn FnMut(JsValue)>;

thread_local! {
    static CONNECT: RefCell<Option<DeviceChange>> = const { RefCell::new(None) };
    static DISCONNECT: RefCell<Option<DeviceChange>> = const { RefCell::new(None) };
}

#[derive(Clone, PartialEq)]
pub(super) enum Device {
    Hid { hid: HidDevice, bluetooth: bool },
    Gatt(BluetoothDevice),
}

pub fn bluetooth_supported() -> bool {
    navigator()
        .and_then(|n| n.bluetooth())
        .is_some_and(|bt| Reflect::get(&bt, &"requestDevice".into()).is_ok_and(|f| f.is_function()))
}

pub(super) async fn choose_bluetooth() -> Result<Device, String> {
    let bt = navigator()
        .and_then(|n| n.bluetooth())
        .ok_or(tr!("web.no_bluetooth"))?;
    let options = RequestDeviceOptions::new();
    let service = gatt_uuid(gatt::SERVICE);
    let filter = BluetoothLeScanFilterInit::new();
    filter.set_services(&[service.into()]);
    options.set_filters(&[filter]);
    let device = JsFuture::from(bt.request_device(&options))
        .await
        .map_err(message)?;
    Ok(Device::Gatt(device))
}

pub fn supported() -> bool {
    navigator()
        .and_then(|n| Reflect::get(&n, &"hid".into()).ok())
        .is_some_and(|v| {
            ["getDevices", "requestDevice"]
                .iter()
                .all(|key| Reflect::get(&v, &(*key).into()).is_ok_and(|f| f.is_function()))
        })
}

impl Device {
    fn keyboard(hid: HidDevice) -> Option<Self> {
        let mut compatible = false;
        let bluetooth = hid.collections().iter().any(|c| {
            let c: web_sys::HidCollectionInfo = c.unchecked_into();
            if c.get_usage_page() != Some(config_protocol::USAGE_PAGE)
                || c.get_usage() != Some(config_protocol::USAGE)
            {
                return false;
            }
            compatible = true;
            [c.get_input_reports(), c.get_output_reports()]
                .into_iter()
                .all(|rs| {
                    rs.is_some_and(|rs| {
                        rs.iter()
                            .any(|r| r.get_report_id() == Some(config_protocol::BLE_ID))
                    })
                })
        });
        if !compatible
            || (!bluetooth
                && keyboards::usb_candidates((hid.vendor_id(), hid.product_id()))
                    .next()
                    .is_none())
        {
            return None;
        }
        Some(Self::Hid { hid, bluetooth })
    }

    pub fn bluetooth(&self) -> bool {
        !matches!(
            self,
            Self::Hid {
                bluetooth: false,
                ..
            }
        )
    }

    pub fn usb(&self) -> Option<(u16, u16)> {
        match self {
            Self::Hid {
                hid,
                bluetooth: false,
            } => Some((hid.vendor_id(), hid.product_id())),
            _ => None,
        }
    }

    pub fn product_name(&self) -> String {
        match self {
            Self::Hid { hid, .. } => hid.product_name(),
            Self::Gatt(d) => d.name().unwrap_or_else(|| tr!("manager.keyboard").into()),
        }
    }

    pub fn matches(&self, gone: &JsValue) -> bool {
        matches!(self, Self::Hid {hid, ..} if JsValue::from(hid.clone()) == *gone)
    }

    pub async fn listen(
        &self,
        receive: impl Fn(&[u8]) + 'static,
        lost: impl Fn() + 'static,
    ) -> Result<Reports, String> {
        let (hid, bluetooth) = match self {
            Self::Hid { hid, bluetooth } => (hid, *bluetooth),
            Self::Gatt(device) => {
                let gatt = device.gatt().ok_or(tr!("web.no_bluetooth"))?;
                JsFuture::from(gatt.connect()).await.map_err(message)?;
                let setup = async {
                    let service = JsFuture::from(
                        gatt.get_primary_service_with_str(&gatt_uuid(gatt::SERVICE)),
                    )
                    .await
                    .map_err(|_| tr!("devices.bluetooth_firmware").to_owned())?;
                    let channel = JsFuture::from(
                        service.get_characteristic_with_str(&gatt_uuid(gatt::CHANNEL)),
                    )
                    .await
                    .map_err(message)?;
                    let input = channel.clone();
                    let listener = DeviceChange::new(move |_| {
                        if let Some(data) = input.value().filter(|d| d.byte_length() == BLE_REPORT)
                        {
                            let frame: [u8; BLE_REPORT] =
                                std::array::from_fn(|i| data.get_uint8(i));
                            receive(&frame);
                        }
                    });
                    let disconnect = DeviceChange::new(move |_| lost());
                    channel
                        .set_oncharacteristicvaluechanged(Some(listener.as_ref().unchecked_ref()));
                    device.set_ongattserverdisconnected(Some(disconnect.as_ref().unchecked_ref()));
                    if let Err(error) = JsFuture::from(channel.start_notifications()).await {
                        channel.set_oncharacteristicvaluechanged(None);
                        device.set_ongattserverdisconnected(None);
                        return Err(message(error));
                    }
                    Ok(Reports {
                        _listener: listener,
                        _disconnect: Some(disconnect),
                        channel: Some(channel),
                    })
                }
                .await;
                if setup.is_err() {
                    gatt.disconnect();
                }
                return setup;
            }
        };
        if !hid.opened() {
            JsFuture::from(hid.open()).await.map_err(message)?;
        }
        let id = if bluetooth {
            config_protocol::BLE_ID
        } else {
            0
        };
        let listener = DeviceChange::new(move |event: JsValue| {
            let event: HidInputReportEvent = event.unchecked_into();
            if event.report_id() != id {
                return;
            }
            let data = event.data();
            if id != 0 && data.byte_length() != BLE_REPORT {
                return;
            }
            let bytes: Vec<u8> = (0..data.byte_length()).map(|i| data.get_uint8(i)).collect();
            receive(&bytes);
        });
        hid.set_oninputreport(Some(listener.as_ref().unchecked_ref()));
        Ok(Reports {
            _listener: listener,
            _disconnect: None,
            channel: None,
        })
    }

    pub fn close(&self, reports: &Reports) {
        match self {
            Self::Hid { hid, .. } => {
                hid.set_oninputreport(None);
                let _ = hid.close();
            }
            Self::Gatt(device) => {
                device.set_ongattserverdisconnected(None);
                if let Some(channel) = &reports.channel {
                    channel.set_oncharacteristicvaluechanged(None);
                }
                if let Some(gatt) = device.gatt() {
                    gatt.disconnect();
                }
            }
        }
    }

    pub fn opened(&self) -> bool {
        match self {
            Self::Hid { hid, .. } => hid.opened(),
            Self::Gatt(device) => device.gatt().is_some_and(|g| g.connected()),
        }
    }

    pub async fn write(&self, reports: &Reports, frame: &mut [u8]) -> Result<(), String> {
        match self {
            Self::Hid { hid, bluetooth } => {
                let id = if *bluetooth {
                    config_protocol::BLE_ID
                } else {
                    0
                };
                let sent = hid.send_report_with_u8_slice(id, frame).map_err(message)?;
                JsFuture::from(sent).await.map_err(message)?;
            }
            Self::Gatt(_) => {
                let channel = reports
                    .channel
                    .as_ref()
                    .ok_or(tr!("web.keyboard_disconnected"))?;
                let sent = channel
                    .write_value_with_response_with_u8_slice(frame)
                    .map_err(message)?;
                JsFuture::from(sent).await.map_err(message)?;
            }
        }
        Ok(())
    }
}

pub(super) async fn choose(usb: Option<(u16, u16)>) -> Result<Device, String> {
    if !supported() {
        return Err(tr!("transport.use_a_desktop_browser_with_webhid_such").into());
    }
    let hid = navigator()
        .ok_or(tr!("transport.this_browser_has_no_navigator"))?
        .hid();
    let filter = HidDeviceFilter::new();
    if let Some((vendor, product)) = usb {
        filter.set_vendor_id(vendor.into());
        filter.set_product_id(product);
    }
    filter.set_usage_page(config_protocol::USAGE_PAGE);
    filter.set_usage(config_protocol::USAGE);
    let options = HidDeviceRequestOptions::new(&[filter]);
    let picked: Array = JsFuture::from(hid.request_device(&options))
        .await
        .map_err(message)?
        .unchecked_into();
    let device: HidDevice = picked
        .get(0)
        .dyn_into()
        .map_err(|_| tr!("transport.no_keyboard_was_chosen").to_string())?;
    Device::keyboard(device).ok_or_else(|| tr!("transport.choose_supported_keyboard").into())
}

pub(super) async fn granted() -> Result<Vec<Device>, String> {
    if !supported() {
        return Ok(Vec::new());
    }
    let hid = navigator()
        .ok_or(tr!("transport.this_browser_has_no_navigator"))?
        .hid();
    let known: Array = JsFuture::from(hid.get_devices())
        .await
        .map_err(message)?
        .unchecked_into();
    Ok(known
        .iter()
        .filter_map(|d| d.dyn_into::<HidDevice>().ok())
        .filter_map(Device::keyboard)
        .collect())
}

pub(super) fn watch(added: impl Fn() + 'static, gone: impl Fn(JsValue) + 'static) {
    if !supported() {
        return;
    }
    let Some(nav) = navigator() else { return };
    let connect = DeviceChange::new(move |_| added());
    let disconnect = DeviceChange::new(move |event: JsValue| {
        if let Ok(device) = Reflect::get(&event, &"device".into()) {
            gone(device);
        }
    });
    let on = Some(connect.as_ref().unchecked_ref());
    let off = Some(disconnect.as_ref().unchecked_ref());
    nav.hid().set_onconnect(on);
    nav.hid().set_ondisconnect(off);
    CONNECT.with(|c| *c.borrow_mut() = Some(connect));
    DISCONNECT.with(|d| *d.borrow_mut() = Some(disconnect));
}
