use super::{message, navigator};
use js_sys::{Array, Reflect};
use std::cell::RefCell;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{HidDevice, HidDeviceFilter, HidDeviceRequestOptions, HidInputReportEvent};

pub(super) type Reports = Closure<dyn FnMut(HidInputReportEvent)>;
type DeviceChange = Closure<dyn FnMut(JsValue)>;

thread_local! {
    static CONNECT: RefCell<Option<DeviceChange>> = const { RefCell::new(None) };
    static DISCONNECT: RefCell<Option<DeviceChange>> = const { RefCell::new(None) };
}

#[derive(Clone, PartialEq)]
pub(super) struct Device(HidDevice);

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
    pub fn bluetooth(&self) -> bool {
        self.0.collections().iter().any(|c| {
            let c: web_sys::HidCollectionInfo = c.unchecked_into();
            c.get_usage_page() == Some(config_protocol::USAGE_PAGE)
                && c.get_usage() == Some(config_protocol::USAGE)
                && [c.get_input_reports(), c.get_output_reports()]
                    .into_iter()
                    .all(|rs| {
                        rs.is_some_and(|rs| {
                            rs.iter()
                                .any(|r| r.get_report_id() == Some(config_protocol::BLE_ID))
                        })
                    })
        })
    }
    pub fn id(&self) -> (u16, u16) {
        (self.0.vendor_id(), self.0.product_id())
    }

    pub fn product_name(&self) -> String {
        self.0.product_name()
    }

    pub fn matches(&self, gone: &JsValue) -> bool {
        JsValue::from(self.0.clone()) == *gone
    }

    pub async fn listen(&self, receive: impl Fn(&[u8]) + 'static) -> Result<Reports, String> {
        if !self.opened() {
            JsFuture::from(self.0.open()).await.map_err(message)?;
        }
        let bluetooth = self.bluetooth();
        let id = if bluetooth {
            config_protocol::BLE_ID
        } else {
            0
        };
        let listener = Reports::new(move |event: HidInputReportEvent| {
            if event.report_id() != id {
                return;
            }
            let data = event.data();
            if bluetooth && data.byte_length() != config_protocol::BLE_REPORT {
                return;
            }
            let bytes: Vec<u8> = (0..data.byte_length()).map(|i| data.get_uint8(i)).collect();
            receive(&bytes);
        });
        self.0
            .set_oninputreport(Some(listener.as_ref().unchecked_ref()));
        Ok(listener)
    }

    pub fn close(&self) {
        self.0.set_oninputreport(None);
        let _ = self.0.close();
    }

    pub fn opened(&self) -> bool {
        self.0.opened()
    }

    pub async fn write(&self, frame: &mut [u8]) -> Result<(), String> {
        let id = if frame.len() == config_protocol::BLE_REPORT {
            config_protocol::BLE_ID
        } else {
            0
        };
        let sent = self
            .0
            .send_report_with_u8_slice(id, frame)
            .map_err(message)?;
        JsFuture::from(sent).await.map_err(message)?;
        Ok(())
    }
}

pub(super) async fn choose(usb: Option<(u16, u16)>) -> Result<Device, String> {
    if !supported() {
        return Err("Use a desktop browser with WebHID, such as Chrome or Edge.".into());
    }
    let hid = navigator().ok_or("This browser has no navigator.")?.hid();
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
        .map_err(|_| "No keyboard was chosen.".to_string())?;
    Ok(Device(device))
}

pub(super) async fn granted() -> Result<Vec<Device>, String> {
    if !supported() {
        return Ok(Vec::new());
    }
    let hid = navigator().ok_or("This browser has no navigator.")?.hid();
    let known: Array = JsFuture::from(hid.get_devices())
        .await
        .map_err(message)?
        .unchecked_into();
    Ok(known
        .iter()
        .filter_map(|d| d.dyn_into::<HidDevice>().ok())
        .filter(|device| {
            device.collections().iter().any(|c| {
                let c: web_sys::HidCollectionInfo = c.unchecked_into();
                (c.get_usage_page(), c.get_usage())
                    == (
                        Some(config_protocol::USAGE_PAGE),
                        Some(config_protocol::USAGE),
                    )
            })
        })
        .map(Device)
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
