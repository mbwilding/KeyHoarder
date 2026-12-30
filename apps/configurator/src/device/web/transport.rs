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
pub(super) struct Device {
    hid: HidDevice,
    bluetooth: bool,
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
        Some(Self { hid, bluetooth })
    }

    pub fn bluetooth(&self) -> bool {
        self.bluetooth
    }

    pub fn usb(&self) -> Option<(u16, u16)> {
        (!self.bluetooth).then(|| (self.hid.vendor_id(), self.hid.product_id()))
    }

    pub fn product_name(&self) -> String {
        self.hid.product_name()
    }

    pub fn matches(&self, gone: &JsValue) -> bool {
        JsValue::from(self.hid.clone()) == *gone
    }

    pub async fn listen(&self, receive: impl Fn(&[u8]) + 'static) -> Result<Reports, String> {
        if !self.opened() {
            JsFuture::from(self.hid.open()).await.map_err(message)?;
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
        self.hid
            .set_oninputreport(Some(listener.as_ref().unchecked_ref()));
        Ok(listener)
    }

    pub fn close(&self) {
        self.hid.set_oninputreport(None);
        let _ = self.hid.close();
    }

    pub fn opened(&self) -> bool {
        self.hid.opened()
    }

    pub async fn write(&self, frame: &mut [u8]) -> Result<(), String> {
        let id = if frame.len() == config_protocol::BLE_REPORT {
            config_protocol::BLE_ID
        } else {
            0
        };
        let sent = self
            .hid
            .send_report_with_u8_slice(id, frame)
            .map_err(message)?;
        JsFuture::from(sent).await.map_err(message)?;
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
