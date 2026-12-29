use core::{
    cell::Cell,
    ptr,
    sync::atomic::{Ordering, compiler_fence},
};
#[cfg(not(feature = "radio-trial"))]
use cortex_m::interrupt::{Mutex, free};
#[cfg(feature = "radio-trial")]
use critical_section::{Mutex, with as free};
use dygma_neuron_wireless::bridge::{self, Socket};
use dygma_protocol::{
    SLOT_SIZE,
    spi::{MAX_TRANSFER, Rearm},
};
use dygma_split_link::wired::Port;
use embassy_nrf::{
    Peri, bind_interrupts,
    gpio::OutputDrive,
    interrupt::{
        self, InterruptExt, Priority,
        typelevel::{self, Handler},
    },
    pac::{self, spis::Spis as Registers},
    peripherals::{P0_00, P0_01, P0_02, P0_03, P0_11, P0_17, P0_20, P1_09, SPI2, TWISPI1},
    spis::{BitOrder, Config, InterruptHandler, MODE_1, Spis},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

bind_interrupts!(struct Irqs {
    TWISPI1 => InterruptHandler<TWISPI1>, First;
    SPI2 => InterruptHandler<SPI2>, Second;
});

struct First;
struct Second;

static ONE: Shared = Shared::new(Port::One);
static TWO: Shared = Shared::new(Port::Two);

impl Handler<typelevel::TWISPI1> for First {
    unsafe fn on_interrupt() {
        ONE.complete(pac::SPIS1);
    }
}

impl Handler<typelevel::SPI2> for Second {
    unsafe fn on_interrupt() {
        TWO.complete(pac::SPIS2);
    }
}

struct Buffers {
    rx: [[u8; MAX_TRANSFER]; 2],
    tx: [u8; 2 + SLOT_SIZE],
}

#[derive(Clone, Copy)]
struct Flight {
    index: usize,
    plan: Rearm,
    last: u32,
    limit_ms: u32,
    headers: usize,
}

#[derive(Clone, Copy)]
enum Pending {
    Idle,
    Acquire,
    Transfer(Flight),
}

// Reserve headers for the stock preflight, write request and grant poll.
const HEADERS: usize = 3;

enum Completion {
    Acquired,
    Header([u8; 2]),
    Bank { count: Option<usize>, ahead: bool },
}

struct Shared {
    port: Port,
    memory: Mutex<Cell<Buffers>>,
    pending: Mutex<Cell<Pending>>,
    done: [Signal<CriticalSectionRawMutex, Completion>; HEADERS + 1],
}

impl Shared {
    const fn new(port: Port) -> Self {
        Self {
            port,
            memory: Mutex::new(Cell::new(Buffers {
                rx: [[0; MAX_TRANSFER]; 2],
                tx: [0; 2 + SLOT_SIZE],
            })),
            pending: Mutex::new(Cell::new(Pending::Idle)),
            done: [const { Signal::new() }; HEADERS + 1],
        }
    }

    fn set_pending(&self, pending: Pending) {
        free(|cs| self.pending.borrow(cs).set(pending));
    }

    fn retire(&self, consumed: usize) -> usize {
        free(|cs| {
            let pending = self.pending.borrow(cs);
            // Reuse slots only once the reader catches the interrupt writer.
            if let Pending::Transfer(mut flight) = pending.get()
                && flight.headers == consumed
            {
                flight.headers = 0;
                pending.set(Pending::Transfer(flight));
                return 0;
            }
            consumed
        })
    }

    // Static banks keep DMA pointers valid even if the async task stops.
    fn memory(&self) -> Banks {
        free(|cs| Banks(self.memory.borrow(cs).as_ptr()))
    }
}

struct Banks(*mut Buffers);

impl Banks {
    fn rx(&self, index: usize) -> *mut u8 {
        unsafe { ptr::addr_of_mut!((*self.0).rx[index]).cast() }
    }

    // Only the semaphore owner writes TX and arms the next RX bank.
    #[inline(always)]
    fn arm(&self, r: Registers, index: usize, reply: &[u8]) {
        let tx = unsafe { ptr::addr_of_mut!((*self.0).tx).cast::<u8>() };
        assert!(reply.len() <= 2 + SLOT_SIZE);
        unsafe { ptr::copy_nonoverlapping(reply.as_ptr(), tx, reply.len()) };
        r.status().write(|w| {
            w.set_overflow(true);
            w.set_overread(true);
        });
        r.dma().tx().ptr().write_value(tx as u32);
        r.dma()
            .tx()
            .maxcnt()
            .write(|w| w.set_maxcnt(reply.len() as _));
        r.dma().rx().ptr().write_value(self.rx(index) as u32);
        r.dma()
            .rx()
            .maxcnt()
            .write(|w| w.set_maxcnt(MAX_TRANSFER as _));
        compiler_fence(Ordering::SeqCst);
        Self::release(r);
    }

    // Keep a single RELEASE store for the QEMU trace.
    #[inline(never)]
    fn release(r: Registers) {
        r.events_end().write_value(0);
        r.tasks_release().write_value(1);
    }
}

impl Shared {
    fn complete(&self, r: Registers) {
        let (pending, banks) = free(|cs| {
            (
                self.pending.borrow(cs).get(),
                Banks(self.memory.borrow(cs).as_ptr()),
            )
        });
        match pending {
            Pending::Idle => return,
            Pending::Acquire if r.events_acquired().read() == 0 => return,
            Pending::Transfer(_) if r.events_end().read() == 0 => return,
            _ => {}
        }
        if r.semstat().read().0 != 1 {
            r.intenset().write(|w| w.set_acquired(true));
            return;
        }
        r.events_acquired().write_value(0);
        let Pending::Transfer(flight) = pending else {
            self.set_pending(Pending::Idle);
            self.done[0].signal(Completion::Acquired);
            return;
        };
        compiler_fence(Ordering::SeqCst);
        let count = r.dma().rx().amount().read().0 as usize;
        let count = (!r.status().read().overflow() && count <= MAX_TRANSFER).then_some(count);
        #[cfg(feature = "spi-diagnostics")]
        dygma_split_link::diagnostics::port(self.port)
            .end(count, embassy_time::Instant::now().as_millis() as u32);
        let mut next = None;
        let reply = count.and_then(|len| {
            let rx = unsafe { core::slice::from_raw_parts(banks.rx(flight.index), len) };
            let now = embassy_time::Instant::now().as_millis() as u32;
            // Leave half the disconnect interval for a delayed handoff.
            if now.wrapping_sub(flight.last) >= flight.limit_ms {
                return None;
            }
            let reply = flight.plan.reply(rx, bridge::idle(self.port))?;
            if flight.headers < HEADERS
                && let Ok(header) = <[u8; 2]>::try_from(rx)
                && let Some(plan) = flight.plan.after_header(header)
            {
                next = Some((header, plan));
            }
            Some(reply)
        });
        if let Some(reply) = reply {
            if let Some((header, plan)) = next {
                banks.arm(r, flight.index, &reply);
                self.done[flight.headers].signal(Completion::Header(header));
                self.set_pending(Pending::Transfer(Flight {
                    plan,
                    headers: flight.headers + 1,
                    ..flight
                }));
                r.intenset().write(|w| w.set_end(true));
                return;
            }
            banks.arm(r, flight.index ^ 1, &reply);
        } else {
            r.events_end().write_value(0);
        }
        self.set_pending(Pending::Idle);
        self.done[flight.headers].signal(Completion::Bank {
            count,
            ahead: reply.is_some(),
        });
    }
}

enum Next {
    Arm,
    Armed,
    Chained(usize),
}

pub struct Bus {
    _driver: Spis<'static>,
    shared: &'static Shared,
    regs: Registers,
    flight: Flight,
    next: Next,
    exchanging: bool,
    #[cfg(feature = "spi-diagnostics")]
    first: bool,
}

impl Bus {
    fn new(driver: Spis<'static>, shared: &'static Shared, regs: Registers) -> Self {
        Self {
            _driver: driver,
            exchanging: false,
            #[cfg(feature = "spi-diagnostics")]
            first: true,
            shared,
            regs,
            flight: Flight {
                index: 0,
                plan: Rearm::Wait,
                last: 0,
                limit_ms: 0,
                headers: 0,
            },
            next: Next::Arm,
        }
    }
}

fn config() -> Config {
    let mut config = Config::default();
    config.mode = MODE_1;
    config.bit_order = BitOrder::MsbFirst;
    config.orc = 0xff;
    config.def = 0xff;
    config.miso_drive = OutputDrive::Standard;
    config.auto_acquire = true;
    config
}

pub fn one(
    spi: Peri<'static, TWISPI1>,
    cs: Peri<'static, P0_03>,
    sck: Peri<'static, P0_17>,
    miso: Peri<'static, P0_00>,
    mosi: Peri<'static, P0_20>,
) -> Bus {
    interrupt::TWISPI1.set_priority(Priority::P6);
    Bus::new(
        Spis::new(spi, Irqs, cs, sck, miso, mosi, config()),
        &ONE,
        pac::SPIS1,
    )
}

pub fn two(
    spi: Peri<'static, SPI2>,
    cs: Peri<'static, P0_02>,
    sck: Peri<'static, P0_01>,
    miso: Peri<'static, P1_09>,
    mosi: Peri<'static, P0_11>,
) -> Bus {
    interrupt::SPI2.set_priority(Priority::P6);
    Bus::new(
        Spis::new(spi, Irqs, cs, sck, miso, mosi, config()),
        &TWO,
        pac::SPIS2,
    )
}

impl Socket for Bus {
    fn prepare(&mut self, plan: Option<(Rearm, u32, u32)>) {
        (self.flight.plan, self.flight.last, self.flight.limit_ms) = plan.unwrap_or_default();
    }

    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        assert!(!self.exchanging, "cancelled SPIS exchange");
        self.exchanging = true;
        let slot = if let Next::Chained(slot) = self.next {
            slot
        } else {
            let r = self.regs;
            let acquire = matches!(self.next, Next::Arm) && r.semstat().read().0 != 1;
            if acquire {
                r.events_acquired().write_value(0);
                self.shared.set_pending(Pending::Acquire);
                r.intenset().write(|w| w.set_acquired(true));
                r.tasks_acquire().write_value(1);
                assert!(matches!(
                    self.shared.done[0].wait().await,
                    Completion::Acquired
                ));
            }
            if matches!(self.next, Next::Arm) {
                r.events_acquired().write_value(0);
                self.shared.memory().arm(r, self.flight.index, tx);
                #[cfg(feature = "spi-diagnostics")]
                if self.first {
                    dygma_split_link::diagnostics::port(self.shared.port).armed(acquire);
                    self.first = false;
                }
            }
            // Embassy masked END before complete(). A second END can latch during the handoff.
            free(|cs| {
                self.shared
                    .pending
                    .borrow(cs)
                    .set(Pending::Transfer(self.flight));
                r.intenset().write(|w| w.set_end(true));
            });
            0
        };
        let done = self.shared.done[slot].wait().await;
        self.exchanging = false;
        let (count, ahead) = match done {
            Completion::Acquired => unreachable!(),
            Completion::Header(header) => {
                self.next = Next::Chained(self.shared.retire(slot + 1));
                rx.get_mut(..2)?.copy_from_slice(&header);
                return Some(2);
            }
            Completion::Bank { count, ahead } => (count, ahead),
        };
        self.next = if ahead { Next::Armed } else { Next::Arm };
        let source = self.shared.memory().rx(self.flight.index);
        self.flight.index ^= 1;
        let count = count?;
        let dest = rx.get_mut(..count)?;
        unsafe { ptr::copy_nonoverlapping(source, dest.as_mut_ptr(), count) };
        Some(count)
    }
}
