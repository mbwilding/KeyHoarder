//! Nordic SDK 17.1.0, S140 v7.2.0. Only used before the wired drivers start.
use super::{Failure, Mail, Mode, Report, Stage, Trial, restart};
use core::{
    arch::asm,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use dygma_neuron_wireless::{
    ble_host::startup::{self, Backend, Config, Resources, Storage},
    bluetooth::gatt::{
        Characteristic, HID_SERVICE, Handles, REPORT_REFERENCE, RegistrationError, Service,
    },
};
use embassy_nrf::{
    Peripherals,
    interrupt::{self, InterruptExt, Priority},
};

pub(super) static PAIRING: AtomicBool = AtomicBool::new(false);
pub(super) static CONTINUOUS: AtomicBool = AtomicBool::new(false);
pub(super) static DEVICES: AtomicBool = AtomicBool::new(false);

fn typing_mode() -> Mode {
    if DEVICES.load(Ordering::Acquire) {
        Mode::Devices
    } else {
        Mode::Pair
    }
}
static WAKE: embassy_sync::waitqueue::AtomicWaker = embassy_sync::waitqueue::AtomicWaker::new();
static EVENT: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
unsafe extern "C" fn EGU2_SWI2() {
    EVENT.store(true, Ordering::Release);
    WAKE.wake();
    cortex_m::asm::sev();
}

extern "C" fn fault(id: u32, pc: u32, _info: u32) -> ! {
    restart(Mail::Result(Report {
        mode: if PAIRING.load(Ordering::Acquire) {
            typing_mode()
        } else {
            Mode::Ble
        },
        stage: Stage::FAULT,
        result: id,
        detail: pc,
    }))
}

unsafe fn svc<const ID: u8>(mut a: u32, b: u32, c: u32, d: u32) -> Result<(), u32> {
    unsafe {
        asm!("svc {id}", id = const ID,
            inout("r0") a, inlateout("r1") b => _, inlateout("r2") c => _, inlateout("r3") d => _,
            lateout("r12") _);
    }
    if a == 0 { Ok(()) } else { Err(a) }
}

fn address<T>(value: &T) -> u32 {
    ptr::from_ref(value) as u32
}

fn output<T>(value: &mut T) -> u32 {
    ptr::from_mut(value) as u32
}

pub(super) fn require_disabled() -> Result<(), Failure> {
    let mut enabled = 1u8;
    unsafe { svc::<0x12>(output(&mut enabled), 0, 0, 0) }.map_err(|e| (Stage::STACK, e, 0x12))?;
    if enabled != 0 {
        return Err((Stage::STACK, 1, 0x12));
    }
    Ok(())
}

#[derive(Default)]
struct Stack {
    used: u32,
}

impl Backend for Stack {
    type Error = u32;
    fn enable_softdevice(&mut self, clock: [u8; 4]) -> Result<(), u32> {
        if !crate::critical::enter_ble() {
            return Err(0xffff_0001);
        }
        unsafe { svc::<0x10>(address(&clock), fault as *const () as u32, 0, 0) }
    }
    fn enable_events(&mut self, irq: u8) -> Result<(), u32> {
        if irq != interrupt::EGU2_SWI2 as u8 {
            return Err(irq.into());
        }
        interrupt::EGU2_SWI2.set_priority(Priority::P6);
        unsafe { interrupt::EGU2_SWI2.enable() };
        Ok(())
    }
    fn configure(&mut self, id: u32, cfg: &Config, ram: u32) -> Result<(), u32> {
        unsafe { svc::<0x69>(id, address(cfg), ram, 0) }
    }
    fn enable_ble(&mut self, ram: &mut u32) -> Result<(), u32> {
        unsafe { svc::<0x60>(output(ram), 0, 0, 0) }?;
        self.used = *ram;
        Ok(())
    }
}

fn startup_failure(failure: startup::Failure<u32>) -> Failure {
    use startup::{Conflict, Failure::*};
    match failure {
        Conflict(c) => (
            Stage::RESOURCES,
            match c {
                Conflict::Interrupt(i) => 0x100 + i as u32,
                Conflict::Priority(i) => 0x200 + i as u32,
                Conflict::Channels => 0x300,
                Conflict::Group(i) => 0x400 + i as u32,
                Conflict::Storage => 0x500,
            },
            0,
        ),
        SoftDevice(e) => (Stage::ENABLE, e, 0),
        Events(e) => (Stage::EVENTS, e, 0),
        Config(id, e) => (Stage::CONFIG, e, id),
        Ble(actual, e) => (Stage::MEMORY, e, actual),
        Ram(actual) => (Stage::MEMORY, 1, actual),
    }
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
const ENCRYPTED: u8 = dygma_neuron_wireless::ble_host::pairing::LEVEL;
const STACK_VALUE: u8 = 2;
const BLUETOOTH: u32 = 1 << 16;

fn add(service: u16, item: Characteristic) -> Result<Handles, Failure> {
    let props = item.properties();
    let writable = props.write || props.write_without_response;
    let attr_md = [
        if props.read { ENCRYPTED } else { 0 },
        if writable { ENCRYPTED } else { 0 },
        STACK_VALUE,
    ];
    let cccd = [OPEN, ENCRYPTED, STACK_VALUE];
    let uuid = BLUETOOTH | u32::from(item.uuid());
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
    .map_err(|e| (Stage::CHARACTERISTIC, e, uuid))?;
    if let Some(reference) = item.reference() {
        let id = BLUETOOTH | u32::from(REPORT_REFERENCE);
        let md = [ENCRYPTED, 0, STACK_VALUE];
        let attr = Attribute::new(&id, &md, &reference);
        let mut handle = 0u16;
        unsafe { svc::<0xab>(handles[0].into(), address(&attr), output(&mut handle), 0) }
            .map_err(|e| (Stage::DESCRIPTOR, e, u16::from_le_bytes(reference).into()))?;
        if handle == 0 {
            return Err((Stage::DESCRIPTOR, 0, uuid));
        }
    }
    Ok(Handles {
        value: handles[0],
        cccd: handles[2],
    })
}

fn register() -> Result<Service, Failure> {
    let uuid = BLUETOOTH | u32::from(HID_SERVICE);
    let mut service = 0u16;
    unsafe { svc::<0xa8>(1, address(&uuid), output(&mut service), 0) }
        .map_err(|e| (Stage::SERVICE, e, uuid))?;
    if service == 0 {
        return Err((Stage::SERVICE, 0, uuid));
    }
    Service::register(|item| add(service, item)).map_err(|e| match e {
        RegistrationError::Stack(error) => error,
        RegistrationError::InvalidHandles => (Stage::CHARACTERISTIC, 0, 0),
    })
}

static mut AD: [u8; 14] = *b"\x02\x01\x04\x0a\x09Defy Test";

fn advertise() -> Result<u8, Failure> {
    let data = [(&raw mut AD) as u32, 14, 0, 0];
    let params = [5u32, 0, 160, 1000, 0, 1 << 8];
    let mut handle = 0xffu8;
    unsafe { svc::<0x72>(output(&mut handle), address(&data), address(&params), 0) }
        .map_err(|e| (Stage::ADVERTISING, e, 0))?;
    if handle == 0xff {
        return Err((Stage::ADVERTISING, 0, 0));
    }
    unsafe { svc::<0x73>(handle.into(), startup::CONNECTION_TAG.into(), 0, 0) }
        .map_err(|e| (Stage::START, e, handle.into()))?;
    Ok(handle)
}

fn wait(handle: u8) -> Result<(), Failure> {
    const EMPTY: u32 = 5;
    loop {
        while !EVENT.swap(false, Ordering::AcqRel) {
            cortex_m::asm::wfe();
        }
        let mut system = 0u32;
        loop {
            match unsafe { svc::<0x4b>(output(&mut system), 0, 0, 0) } {
                Ok(()) => (),
                Err(EMPTY) => break,
                Err(e) => return Err((Stage::EVENTS, e, 0x4b)),
            }
        }
        let mut event = [0u32; 125];
        loop {
            let mut len = size_of_val(&event) as u16;
            match unsafe { svc::<0x61>(output(&mut event), output(&mut len), 0, 0) } {
                Err(EMPTY) => break,
                Err(e) => return Err((Stage::EVENTS, e, 0x61)),
                Ok(()) => {
                    if !(4..=500).contains(&len) || u32::from(len) != event[0] >> 16 {
                        return Err((Stage::RECEIVE, 1, event[0]));
                    }
                    if event[0] as u16 == 0x26 {
                        if len < 28 || event[2] as u16 != u16::from_le_bytes([1, handle]) {
                            return Err((Stage::RECEIVE, 2, event[2]));
                        }
                        return Ok(());
                    }
                }
            }
        }
    }
}

macro_rules! resources {
    ($p:ident) => {
        Resources {
            radio: $p.RADIO,
            rtc0: $p.RTC0,
            timer0: $p.TIMER0,
            rng: $p.RNG,
            temp: $p.TEMP,
            nvmc: $p.NVMC,
            egu5: $p.EGU5,
            egu2: $p.EGU2,
            ppi_ch17: $p.PPI_CH17,
            ppi_ch18: $p.PPI_CH18,
            ppi_ch19: $p.PPI_CH19,
            ppi_ch20: $p.PPI_CH20,
            ppi_ch21: $p.PPI_CH21,
            ppi_ch22: $p.PPI_CH22,
            ppi_ch23: $p.PPI_CH23,
            ppi_ch24: $p.PPI_CH24,
            ppi_ch25: $p.PPI_CH25,
            ppi_ch26: $p.PPI_CH26,
            ppi_ch27: $p.PPI_CH27,
            ppi_ch28: $p.PPI_CH28,
            ppi_ch29: $p.PPI_CH29,
            ppi_ch30: $p.PPI_CH30,
            ppi_ch31: $p.PPI_CH31,
            ppi_group4: $p.PPI_GROUP4,
            ppi_group5: $p.PPI_GROUP5,
        }
    };
}
#[cfg(any(feature = "first-save", feature = "radio-guest"))]
pub(crate) use resources;

#[cfg(any(feature = "first-save", feature = "radio-guest"))]
#[path = "s140/peer.rs"]
pub(super) mod peer;

pub(super) fn test(p: Peripherals) -> Trial {
    interrupt::RTC1.disable();
    let core = cortex_m::Peripherals::take().ok_or((Stage::RESOURCES, 4, 0))?;
    let resources = resources!(p);
    let mut enabled = resources
        .start(Stack::default(), Storage::Volatile, &core.NVIC)
        .map_err(startup_failure)?;
    let _service = register()?;
    wait(advertise()?)?;
    unsafe { svc::<0x11>(0, 0, 0, 0) }.map_err(|e| (Stage::STOP, e, 0))?;
    Ok(enabled.backend().used)
}
