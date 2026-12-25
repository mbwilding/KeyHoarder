#![no_std]
#![no_main]

#[path = "../../firmware/dygma/defy/neuron-wireless/src/critical.rs"]
mod critical;
#[path = "../replay-guests/examples/common/semihost.rs"]
mod semihost;
mod usb;

use core::{
    arch::asm,
    ptr,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};
use defy_half_loader::{
    Bus, Error,
    backup::SIZE,
    paged::{BUDGET, PAGE_SIZE},
    rescue::{Boundary, Side},
    survey::ResetLines,
};
use dygma_neuron_wireless::recovery::{ScannerBus, paged};
use embassy_nrf as _;

const TOP: u32 = 0x2002_0000;
const STOCK: usize = 0x2004_0000;
const FLASH: usize = 0x2008_0000;
const BATTERY: usize = 0x200c_0000;
const RF: usize = 0x200d_0000;
const WIRED: usize = 0x200e_0000;
const META: usize = 0x200f_0000;
static HITS: AtomicU32 = AtomicU32::new(0);
static NESTED: AtomicU32 = AtomicU32::new(0);

fn interrupt() {
    cortex_m::peripheral::SCB::set_pendsv();
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

#[cortex_m_rt::exception]
fn PendSV() {
    let old = HITS.load(Relaxed);
    cortex_m::peripheral::SCB::set_pendst();
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
    assert_eq!(HITS.load(Relaxed), old + 1);
    NESTED.fetch_add(1, Relaxed);
}

#[cortex_m_rt::exception]
fn SysTick() {
    HITS.fetch_add(1, Relaxed);
}

fn fixture(address: usize, len: usize) -> &'static [u8] {
    unsafe { core::slice::from_raw_parts(address as *const u8, len) }
}

fn payload(index: usize) -> &'static [u8] {
    fixture(
        match index {
            0 => BATTERY,
            2 => RF,
            4 | 5 => WIRED,
            _ => STOCK,
        },
        BUDGET[index].length(),
    )
}

struct Lines(u8);
impl ResetLines for Lines {
    fn both_high(&self) -> bool {
        self.0.is_multiple_of(2)
    }
    fn pull_low(&mut self) {
        assert!(self.both_high());
        self.0 += 1;
    }
    fn release(&mut self) {
        assert!(!self.both_high());
        self.0 += 1;
    }
}

struct Loader {
    boundary: Boundary,
    memory: &'static mut [u8],
    command: u8,
    offset: usize,
    span: usize,
    erases: usize,
    address: u8,
    validated: bool,
    index: usize,
    monitor: bool,
}

impl ScannerBus for Loader {
    fn select_side(&mut self, side: Side) {
        self.address = if side == Side::Left { 0x5a } else { 0x5b };
        self.boundary = Boundary::new(side);
    }

    fn authorise(
        &mut self,
        side: Side,
        plan: &defy_half_loader::paged::Approval,
    ) -> Result<(), Error> {
        assert_eq!(self.span, plan.span());
        assert_eq!(self.erases, 0);
        self.boundary = Boundary::rehearsal(side, plan);
        Ok(())
    }
}

impl Bus for Loader {
    fn write(&mut self, addr: u8, data: &[u8]) -> Result<(), Error> {
        assert_eq!(addr, self.address);
        self.boundary.check(addr, data)?;
        interrupt();
        match data.len() {
            1 => self.command = data[0],
            8 => {
                self.offset = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize - 0x5000;
                if self.command == b'E' {
                    assert_eq!(self.offset, self.erases * PAGE_SIZE);
                    assert!(self.offset + PAGE_SIZE <= self.span);
                    self.memory[self.offset..self.offset + PAGE_SIZE].fill(255);
                    self.erases += 1;
                }
            }
            256 => {
                assert_eq!(self.command, b'W');
                assert!(self.offset + 256 <= self.span);
                let dst = &mut self.memory[self.offset..self.offset + 256];
                assert!(dst.iter().all(|&b| b == 255));
                dst.copy_from_slice(data);
            }
            _ => panic!(),
        }
        Ok(())
    }
    fn read_exact(&mut self, addr: u8, out: &mut [u8]) -> Result<(), Error> {
        assert_eq!(addr, self.address);
        interrupt();
        self.boundary.check_read(addr, out.len())?;
        let start = self.offset;
        match self.command {
            b'I' => {
                let info: [u32; 11] = [
                    0x4b534352, 1, 1, 0, 0x5000, 0x5000, 0x5100, 0x1fb000, 4096, 256, 1024,
                ];
                for (dst, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(info) {
                    *dst = v.to_le_bytes();
                }
            }
            b'R' => out.copy_from_slice(&self.memory[start..start + out.len()]),
            b'E' => out[0] = 1,
            b'W' => out.copy_from_slice(
                &settings_store::crc32(&self.memory[start..start + 256]).to_le_bytes(),
            ),
            b'V' => {
                if self.index >= 4 {
                    let len = u32::from_le_bytes(self.memory[16..20].try_into().unwrap()) as usize;
                    defy_half_loader::Image::parse(
                        &self.memory[..(PAGE_SIZE + len).next_multiple_of(256)],
                    )?;
                    assert!(self.memory[..self.span] == *payload(self.index));
                } else if self.index % 2 == 1 {
                    defy_half_loader::backup::verify(self.memory, fixture(STOCK, SIZE - 256))?;
                } else if self.monitor {
                    defy_half_loader::Image::parse(&self.memory[..BUDGET[self.index].length()])?;
                }
                self.validated = true;
                out[0] = 1;
            }
            _ => panic!(),
        }
        Ok(())
    }
}

#[embassy_executor::main]
async fn main(_spawner: embassy_executor::Spawner) {
    let floor = unsafe { ptr::read_volatile(META as *const u32) };
    let scenario = unsafe { ptr::read_volatile((META + 4) as *const u32) } as usize;
    let main_frame = unsafe { ptr::read_volatile((META + 8) as *const u32) };
    let index = match scenario {
        16..=23 => 4 + scenario % 2,
        12 | 14 => 1,
        13 | 15 => 3,
        _ => scenario % 4,
    };
    let left = scenario < 4 || (scenario >= 12 && scenario % 4 < 2);
    let corrupt = (8..12).contains(&scenario);
    let side = if left { Side::Left } else { Side::Right };
    let plan = &BUDGET[index];
    let memory = unsafe { core::slice::from_raw_parts_mut(FLASH as *mut u8, SIZE) };
    memory.copy_from_slice(fixture(STOCK, SIZE));
    if (12..20).contains(&scenario) {
        let end = if matches!(index, 1 | 4) { 3 } else { 7 } * PAGE_SIZE;
        memory[..16384].copy_from_slice(fixture(WIRED, 16384));
        memory[..256].fill(255);
        memory[256..end].copy_from_slice(&payload(2)[256..end]);
    } else if matches!(index, 0 | 2) {
        if index == 0 || plan.span() <= 10 * PAGE_SIZE {
            memory[..16384].copy_from_slice(fixture(WIRED, 16384));
        }
    } else {
        let data = payload(if index >= 4 {
            (index - 4) * 2
        } else {
            index - 1
        });
        memory[..plan.span()].fill(255);
        memory[..data.len()].copy_from_slice(data);
    }
    let requested = match scenario {
        12..=15 => 3,
        16..=19 => 5,
        _ => index,
    };
    let traffic = usb::Traffic::new(index, left, corrupt, requested);
    let driver = usb::DriverMock {
        traffic: &traffic,
        next_in: 0,
    };
    let mut loader = Loader {
        boundary: Boundary::new(side),
        memory,
        command: 0,
        offset: 0,
        span: plan.span(),
        erases: 0,
        address: 0,
        validated: false,
        index,
        monitor: unsafe { ptr::read_volatile((META + 12) as *const u32) } != 0,
    };
    let mut lines = Lines(0);
    let mut buffers = Default::default();
    let mut scb = unsafe { cortex_m::Peripherals::steal() }.SCB;
    unsafe {
        scb.set_priority(cortex_m::peripheral::scb::SystemHandler::PendSV, 0xe0);
    }
    unsafe extern "C" {
        static __euninit: u8;
    }
    assert!(floor >= ptr::addr_of!(__euninit) as u32 && floor < TOP);
    let start = cortex_m::register::msp::read() - 64;
    assert!(start > floor);
    for at in (floor..start).step_by(4) {
        unsafe {
            ptr::write_volatile(at as *mut u32, 0xa55a5aa5);
        }
    }
    paged::run(
        &mut buffers,
        driver,
        &mut lines,
        &mut loader,
        side,
        &BUDGET,
        async |ms| {
            if ms > 50 {
                core::future::pending::<()>().await;
            }
        },
    )
    .await;
    let lowest = (floor..start)
        .step_by(4)
        .find(|&at| unsafe { ptr::read_volatile(at as *const u32) } != 0xa55a5aa5)
        .unwrap_or(start);
    let hits = HITS.load(Relaxed);
    assert!(hits > SIZE as u32 / 64 && hits == NESTED.load(Relaxed));
    loader.boundary.check(loader.address, b"E").unwrap();
    let mut outside = [0; 8];
    outside[..4].copy_from_slice(&0x9000u32.to_le_bytes());
    outside[4..].copy_from_slice(&(PAGE_SIZE as u32).to_le_bytes());
    assert!(loader.boundary.check(loader.address, &outside).is_err());
    assert_eq!(traffic.accepted.get(), 1);
    assert_eq!(traffic.selections.get(), 2);
    assert_eq!(lines.0, 4);
    assert_eq!(
        traffic.received.get(),
        if corrupt { SIZE } else { 2 * SIZE }
    );
    assert_eq!(loader.validated, !corrupt);
    assert_eq!(
        loader.erases,
        if corrupt { 1 } else { plan.span() / PAGE_SIZE }
    );
    if corrupt {
        assert_ne!(loader.command, b'F');
    } else {
        assert_eq!(loader.command, b'F');
        assert!(loader.memory[..plan.length()] == *payload(index));
        assert!(loader.memory[plan.span()..] == fixture(STOCK, SIZE)[plan.span()..]);
    }
    let reserve = (lowest - floor).checked_sub(main_frame).unwrap();
    semihost::print(format_args!(
        "case {scenario} stack {} plus main {main_frame} reserve {reserve} nested {hits}",
        TOP - lowest
    ));
    assert!(reserve >= 12288);
    exit(0)
}

fn exit(status: u32) -> ! {
    let args = [0x20026u32, status];
    unsafe { asm!("bkpt 0xab",in("r0")0x20u32,in("r1")args.as_ptr(),options(noreturn)) }
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    semihost::print(format_args!("{info}"));
    exit(1)
}
