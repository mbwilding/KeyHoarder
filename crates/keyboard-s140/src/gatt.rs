use core::{arch::asm, ptr};
use usb_composite::bluetooth::gatt::{
    Characteristic, HID_SERVICE, Handles, REPORT_REFERENCE, RegistrationError, Service,
};

pub enum Stage {
    Service,
    Characteristic,
    Descriptor,
}

type Failure = (Stage, u32, u32);

unsafe fn svc<const ID: u8>(mut a: u32, b: u32, c: u32, d: u32) -> Result<(), u32> {
    unsafe {
        asm!("svc {id}", id = const ID,
            inout("r0") a, inlateout("r1") b => _, inlateout("r2") c => _, inlateout("r3") d => _,
            lateout("r12") _);
    }
    if a == 0 { Ok(()) } else { Err(a) }
}

fn output<T>(value: &mut T) -> u32 {
    ptr::from_mut(value) as u32
}

fn address<T>(value: &T) -> u32 {
    ptr::from_ref(value) as u32
}

#[repr(C)]
struct Attribute {
    uuid: u32,
    metadata: u32,
    initial: u16,
    offset: u16,
    maximum: u16,
    reserved: u16,
    data: u32,
}

impl Attribute {
    fn new(uuid: &u32, metadata: &[u8; 3], bytes: &[u8]) -> Self {
        Self {
            uuid: address(uuid),
            metadata: address(metadata),
            initial: bytes.len() as u16,
            offset: 0,
            maximum: bytes.len() as u16,
            reserved: 0,
            data: bytes.as_ptr() as u32,
        }
    }
}

const OPEN: u8 = 0x11;
const ENCRYPTED: u8 = crate::pairing::LEVEL;
const STACK_VALUE: u8 = 2;
const BLUETOOTH: u32 = 1 << 16;

fn add(service: u16, kind: u32, item: Characteristic) -> Result<Handles, Failure> {
    let props = item.properties();
    let writable = props.write || props.write_without_response;
    let attr_md = [
        if props.read { ENCRYPTED } else { 0 },
        if writable { ENCRYPTED } else { 0 },
        STACK_VALUE,
    ];
    let cccd = [OPEN, ENCRYPTED, STACK_VALUE];
    let uuid = kind | u32::from(item.uuid());
    let value = Attribute::new(&uuid, &attr_md, item.initial());
    let mut md = [0u32; 7];
    md[0] = (props.read as u32) << 1
        | (props.write_without_response as u32) << 2
        | (props.write as u32) << 3
        | (props.notify as u32) << 4;
    if props.notify {
        md[5] = address(&cccd);
    }
    let mut handles = [0u16; 4];
    unsafe {
        svc::<0xaa>(
            service.into(),
            address(&md),
            address(&value),
            output(&mut handles),
        )
    }
    .map_err(|e| (Stage::Characteristic, e, uuid))?;
    if let Some(reference) = item.reference() {
        let id = BLUETOOTH | u32::from(REPORT_REFERENCE);
        let md = [ENCRYPTED, 0, STACK_VALUE];
        let attr = Attribute::new(&id, &md, &reference);
        let mut handle = 0u16;
        unsafe { svc::<0xab>(handles[0].into(), address(&attr), output(&mut handle), 0) }
            .map_err(|e| (Stage::Descriptor, e, u16::from_le_bytes(reference).into()))?;
        if handle == 0 {
            return Err((Stage::Descriptor, 0, uuid));
        }
    }
    Ok(Handles {
        value: handles[0],
        cccd: handles[2],
    })
}

fn primary(uuid: u32) -> Result<u16, Failure> {
    let mut service = 0u16;
    unsafe { svc::<0xa8>(1, address(&uuid), output(&mut service), 0) }
        .map_err(|e| (Stage::Service, e, uuid))?;
    if service == 0 {
        return Err((Stage::Service, 0, uuid));
    }
    Ok(service)
}

pub fn register() -> Result<Service, Failure> {
    let service = primary(BLUETOOTH | u32::from(HID_SERVICE))?;
    Service::register(|item| {
        #[cfg(feature = "ble-config")]
        if item == Characteristic::Channel {
            use usb_composite::bluetooth::gatt::config;
            let mut kind = 0u8;
            unsafe {
                svc::<0x62>(
                    address(&config::BASE.to_le_bytes()),
                    output(&mut kind),
                    0,
                    0,
                )
            }
            .map_err(|e| (Stage::Service, e, 0x62))?;
            let kind = u32::from(kind) << 16;
            let config = primary(kind | u32::from(config::SERVICE))?;
            return add(config, kind, item);
        }
        add(service, BLUETOOTH, item)
    })
    .map_err(|e| match e {
        RegistrationError::Stack(error) => error,
        RegistrationError::InvalidHandles => (Stage::Characteristic, 0, 0),
    })
}

pub fn advertisement(start: u32, len: u32) -> [u32; 4] {
    #[cfg(feature = "ble-config")]
    {
        use usb_composite::bluetooth::gatt::config::SERVICE_ADVERTISEMENT;
        static mut SCAN: [u8; SERVICE_ADVERTISEMENT.len()] = SERVICE_ADVERTISEMENT;
        [
            start,
            len,
            (&raw mut SCAN) as u32,
            SERVICE_ADVERTISEMENT.len() as u32,
        ]
    }
    #[cfg(not(feature = "ble-config"))]
    [start, len, 0, 0]
}

pub fn request_security(handle: u16, parameters: &[u8; 5]) -> Result<(), u32> {
    const NRF_ERROR_INVALID_STATE: u32 = 8;
    match unsafe { svc::<0x7e>(handle.into(), address(parameters), 0, 0) } {
        // The host can already have queued encryption. Still require the security events.
        Err(NRF_ERROR_INVALID_STATE) => Ok(()),
        result => result,
    }
}

pub fn mtu(handle: u16, size: u16) -> bool {
    unsafe { svc::<0xb5>(handle.into(), size.into(), 0, 0) }.is_ok()
}

pub fn subscription(handle: u16, cccd: u16) -> Result<bool, u32> {
    let mut value = u16::MAX;
    let mut read = [2, output(&mut value)];
    unsafe { svc::<0xad>(handle.into(), cccd.into(), output(&mut read), 0) }?;
    if read[0] != 2 || value > 1 {
        return Err(5);
    }
    Ok(value == 1)
}

pub fn notify(handle: u16, attr: u16, data: &[u8]) -> Result<(), u32> {
    let mut len = data.len() as u16;
    let args = [
        u32::from(attr) | 1 << 16,
        0,
        output(&mut len),
        data.as_ptr() as u32,
    ];
    unsafe { svc::<0xae>(handle.into(), address(&args), 0, 0) }?;
    if usize::from(len) != data.len() {
        return Err(0xffff_0002);
    }
    Ok(())
}
