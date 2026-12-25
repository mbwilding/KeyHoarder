use crate::{
    Half, Step,
    matrix::{Matrix, Pins},
};
use dygma_protocol::Error;

mod boot;
mod dma;
#[cfg(feature = "dock-budget")]
mod dock;
mod idle;
#[cfg(any(test, feature = "shared-spi"))]
mod shared;
mod strip;
#[cfg(all(
    feature = "dock-budget",
    feature = "mixed-budget",
    any(test, target_os = "none")
))]
mod trace;

const SIO: usize = 0xd0000000;
const IO: usize = 0x40014000;
const PADS: usize = 0x4001c000;
const TIMER: usize = 0x40054028;
const RESET: usize = 0x4000c000;
const SPI: usize = 0x4003c000;
const STATUS: usize = SPI + 12;
const DATA: usize = SPI + 8;
const NEURON: u8 = 21;
const LED: u8 = 19;
const RADIO_CS: u8 = 18;
const ENABLE: u8 = 15;
const KEYS_ONLY: bool = !crate::LIGHTING || cfg!(all(feature = "keys-only", target_os = "none"));
const REARM_US: u32 = 131;

trait Registers {
    fn stage_strip(&mut self, frame: &[u32; 53]) -> u32;
    fn stage(&mut self, frame: &[u8; 200]) -> (u32, u32);
    fn read(&self, addr: usize) -> u32;
    fn write(&mut self, addr: usize, value: u32);
}

#[derive(Default)]
struct Shift {
    start: u32,
    sent: usize,
    received: usize,
}

struct Port<R> {
    shift: Option<Shift>,
    strip: Option<strip::Strip>,
    regs: R,
    released: Option<u32>,
    ready: bool,
}

impl<R: Registers> Port<R> {
    fn function(&mut self, pin: u8, function: u32) {
        self.regs.write(IO + 4 + 8 * usize::from(pin), function);
    }

    fn output(&mut self, pin: u8, high: bool) {
        self.set(pin, high);
        self.function(pin, 5);
        self.regs.write(SIO + 36, 1 << pin);
    }

    fn reset_bus(&mut self) -> Result<(), Error> {
        self.disable_strip();
        self.reset_peripherals((1 << 16) | (1 << 2))
    }

    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    fn release_bus(&mut self) -> Result<(), Error> {
        const SELECTS: u32 = 1 << RADIO_CS | 1 << NEURON | 1 << LED;
        self.regs.write(SIO + 20, SELECTS);
        self.released = Some(self.regs.read(TIMER));
        self.reset_bus()
    }

    fn reset_peripherals(&mut self, mask: u32) -> Result<(), Error> {
        self.ready = false;
        self.regs.write(RESET + 0x2000, mask);
        self.regs.write(RESET + 0x3000, mask);
        for _ in 0..1024 {
            if self.regs.read(RESET + 8) & mask == mask {
                self.regs.write(SPI + 16, 2);
                self.ready = true;
                return Ok(());
            }
        }
        Err(Error::Truncated)
    }

    fn setup(&mut self) -> Result<(), Error> {
        self.output_high(RADIO_CS);
        self.output_high(NEURON);
        self.output_high(LED);
        self.output(ENABLE, false);
        self.reset_bus()?;
        for pin in [20, 22, 23] {
            self.function(pin, 1);
        }
        Ok(())
    }

    fn select(&mut self, cs: u8) -> Result<(), Error> {
        if !self.ready {
            self.reset_bus()?;
        }
        let phase = cs == NEURON;
        self.regs.write(SPI + 4, 0);
        self.regs.write(SPI, (11 << 8) | ((phase as u32) << 7) | 7);
        self.regs.write(SPI + 4, 2);
        self.set(cs, false);
        Ok(())
    }

    fn progress(&mut self, bytes: &mut [u8]) -> Result<bool, Error> {
        let shift = self.shift.as_mut().unwrap();
        #[cfg(not(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        )))]
        if self.regs.read(TIMER).wrapping_sub(shift.start) >= 100 + 10 * bytes.len() as u32 {
            return Err(Error::Truncated);
        }
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        let (now, from) = (self.regs.read(TIMER), (shift.sent, shift.received));
        for _ in 0..8 {
            let status = self.regs.read(STATUS);
            if shift.received == bytes.len() && status & 16 == 0 {
                return Ok(true);
            }
            let mut advanced = false;
            if status & 4 != 0 && shift.received < shift.sent {
                bytes[shift.received] = self.regs.read(DATA) as u8;
                shift.received += 1;
                advanced = true;
            }
            if status & 2 != 0 && shift.sent < bytes.len() && shift.sent - shift.received < 8 {
                self.regs.write(DATA, u32::from(bytes[shift.sent]));
                shift.sent += 1;
                advanced = true;
            }
            if !advanced {
                break;
            }
        }
        // Judge the bus by its progress, not by how late the scanner looked.
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        {
            if from != (shift.sent, shift.received) {
                shift.start = now;
            } else if now.wrapping_sub(shift.start) >= 100 + 10 * bytes.len() as u32 {
                return Err(Error::Truncated);
            }
        }
        Ok(false)
    }

    fn rearming(&self) -> bool {
        self.released
            .is_some_and(|last| self.regs.read(TIMER).wrapping_sub(last) < REARM_US)
    }

    fn start_shift(&mut self) {
        self.shift = Some(Shift {
            start: self.regs.read(TIMER),
            ..Shift::default()
        });
    }

    #[cfg_attr(all(feature = "layout", not(feature = "keys-only")), inline(always))]
    fn transfer(&mut self, cs: u8, bytes: &mut [u8]) -> Result<bool, Error> {
        if self.shift.is_none() {
            if cs == NEURON && self.rearming() {
                return Ok(false);
            }
            self.select(cs)?;
            self.start_shift();
        }
        let result = self.progress(bytes);
        if result == Ok(false) {
            return result;
        }
        self.shift = None;
        self.set(cs, true);
        if cs == NEURON {
            self.released = Some(self.regs.read(TIMER));
        }
        if result.is_err() {
            self.reset_peripherals(1 << 16)?;
        }
        result
    }

    fn startup_write(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
        while !self.transfer(LED, bytes)? {}
        Ok(())
    }

    fn page(&mut self, page: u8, values: &[u8; 198]) -> Result<(), Error> {
        let mut frame = [0; 200];
        frame[..2].copy_from_slice(&[page, 1]);
        frame[2..].copy_from_slice(values);
        self.startup_write(&mut frame)
    }

    fn start_leds(&mut self, current: u8) -> Result<(), Error> {
        self.set(ENABLE, true);
        self.delay_us(1000);
        self.startup_write(&mut [0x52, 0, 0x28])?;
        self.startup_write(&mut [0x52, 2, 0xb3])?;
        self.startup_write(&mut [0x52, 1, current])?;
        self.page(0x51, &[255; 198])?;
        self.page(0x50, &[0; 198])?;
        self.startup_write(&mut [0x52, 0, 0x29])
    }
}

impl<R: Registers> Pins for Port<R> {
    fn input_pull_up(&mut self, gpio: u8) {
        self.regs.write(SIO + 40, 1 << gpio);
        self.regs.write(PADS + 4 + 4 * usize::from(gpio), 0x5a);
        self.function(gpio, 5);
    }

    #[cfg_attr(feature = "layout", inline(never))]
    fn output_high(&mut self, gpio: u8) {
        self.output(gpio, true);
    }

    fn set(&mut self, gpio: u8, high: bool) {
        self.regs.write(SIO + if high { 20 } else { 24 }, 1 << gpio);
    }

    fn levels(&self) -> u32 {
        self.regs.read(SIO + 4)
    }

    fn delay_us(&mut self, us: u32) {
        let start = self.regs.read(TIMER);
        while self.regs.read(TIMER).wrapping_sub(start) < us {}
    }
}

trait Cable: Sized {
    #[cfg(any(test, feature = "shared-spi"))]
    fn watch_ready(&self, _now: u32) -> bool {
        false
    }

    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    fn note_transport(&mut self, _fault: (u32, u16)) {}

    fn cable(&mut self) -> &mut Half;

    #[cfg(any(test, feature = "shared-spi"))]
    fn wireless<R: idle::Wait>(
        _driver: &mut Driver<R, Self>,
        _scheduler: &mut idle::Scheduler,
    ) -> Option<Result<(), Error>> {
        None
    }

    #[cfg(any(test, feature = "shared-spi"))]
    fn schedule_radio(
        &mut self,
        _now: u32,
        _link: &mut crate::coprocessor::spi::Link,
    ) -> Result<Option<u32>, Error> {
        Ok(None)
    }

    #[cfg(any(test, feature = "shared-spi"))]
    fn radio_event(&mut self, now: u32, frame: crate::coprocessor::Frame<'_>) -> Result<(), Error>;

    #[cfg(any(test, feature = "shared-spi"))]
    fn contain_fault(&mut self) -> bool {
        false
    }
}

impl Cable for Half {
    fn cable(&mut self) -> &mut Half {
        self
    }

    #[cfg(any(test, feature = "shared-spi"))]
    fn radio_event(&mut self, _: u32, frame: crate::coprocessor::Frame<'_>) -> Result<(), Error> {
        self.battery_event(frame)
    }
}

struct Driver<R, H = Half> {
    matrix: Matrix<Port<R>>,
    half: H,
    pending: Option<u32>,
    due: Option<u32>,
    displayed: Option<[u8; 198]>,
    #[cfg(any(test, feature = "shared-spi"))]
    radio: shared::Bus,
}

impl<R: Registers> Driver<R> {
    fn new(regs: R, current: u8) -> Result<Self, Error> {
        let mut port = Port {
            regs,
            released: None,
            shift: None,
            strip: None,
            ready: false,
        };
        port.setup()?;
        let (mut matrix, side) = Matrix::initialise(port);
        if !KEYS_ONLY && let Err(err) = matrix.0.start_leds(current) {
            matrix.0.set(ENABLE, false);
            return Err(err);
        }
        Ok(Self {
            matrix,
            half: Half::new(side),
            pending: None,
            due: None,
            displayed: Some([0; 198]),
            #[cfg(any(test, feature = "shared-spi"))]
            radio: shared::Bus::default(),
        })
    }

    fn poll(&mut self) -> Result<bool, Error> {
        self.poll_at(self.due.or(self.half.last_poll).unwrap_or_default())
    }
}

impl<R: Registers, H: Cable> Driver<R, H> {
    fn paint(&mut self, frame: [u8; 198]) -> Result<(), Error> {
        if !KEYS_ONLY && self.displayed.as_ref() != Some(&frame) {
            self.displayed = None;
            self.pending = Some(self.matrix.0.begin_pwm(&frame)?);
            self.displayed = Some(frame);
        }
        Ok(())
    }

    fn poll_pwm(&mut self) -> Result<bool, Error> {
        let Some(start) = self.pending else {
            return Ok(true);
        };
        match self.matrix.0.finish_pwm(start) {
            Ok(false) => Ok(false),
            result => {
                self.pending = None;
                if result.is_err() {
                    self.displayed = None;
                }
                result
            }
        }
    }

    fn poll_spi(&mut self, _now: u32) -> Result<bool, Error> {
        #[cfg(any(test, feature = "shared-spi"))]
        if !self.radio.active() {
            self.radio.link.cancel_radio();
        }
        if !self.poll_pwm()? {
            return Ok(false);
        }
        #[cfg(any(test, feature = "shared-spi"))]
        if self.radio.ready() {
            let half = self.half.cable();
            let wired = self.due.is_some() || !matches!(half.step, Step::Idle);
            if !self.radio.active() && self.key_priority() {
                return self.poll_wired();
            }
            let port = &mut self.matrix.0;
            if self.radio.active() || (port.shift.is_none() && (!wired || port.rearming())) {
                if !self.radio.active() {
                    self.radio.link.expire_queued(_now);
                }
                let result = self
                    .radio
                    .service(port, |frame| self.half.radio_event(_now, frame));
                if let Err(error) = result {
                    if !self.half.contain_fault() {
                        return Err(error);
                    }
                    self.radio.link.reset_session();
                }
                return Ok(!wired && !self.radio.ready());
            }
            self.poll_wired()?;
            return Ok(false);
        }
        self.poll_wired()
    }

    fn poll_wired(&mut self) -> Result<bool, Error> {
        let half = self.half.cable();
        if matches!(half.step, Step::Idle) {
            let Some(now) = self.due.take() else {
                return Ok(true);
            };
            half.begin(now)?;
        }
        let result = half.advance(|bytes| self.matrix.0.transfer(NEURON, bytes));
        #[cfg(any(test, feature = "mixed-budget"))]
        if result.is_err() {
            self.radio.wired_error = true;
        }
        if result == Ok(false) {
            return result;
        }
        if core::mem::take(&mut half.repaint) || self.displayed.is_none() {
            if let Some(strip) = &mut self.matrix.0.strip {
                strip.refresh();
            }
            let frame = half.lights().key_buffer();
            self.paint(frame)?;
        }
        result.map(|_| self.due.is_none() && self.pending.is_none())
    }

    fn poll_at(&mut self, now: u32) -> Result<bool, Error> {
        let idle = self.poll_spi(now)?;
        let strip_idle = self.matrix.0.poll_strip(self.half.cable().lights())?;
        Ok(idle && strip_idle)
    }

    fn scan(&mut self, now_ms: u32) -> Result<(), Error> {
        let rows = self.matrix.sample();
        self.half.cable().scan_cable(now_ms, rows);
        self.due = Some(now_ms);
        self.poll_at(now_ms).map(|_| ())
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[allow(unsafe_code)]
mod hardware {
    use super::*;

    struct Mmio;

    static mut TX: [u8; 200] = [0; 200];
    static mut STRIP: [u32; 53] = [0; 53];
    static mut SINK: u8 = 0;

    impl idle::Wait for Mmio {
        fn wait(&mut self) {
            unsafe { core::arch::asm!("dsb", "wfi", options(nostack, preserves_flags)) };
        }
    }

    impl Registers for Mmio {
        fn stage_strip(&mut self, frame: &[u32; 53]) -> u32 {
            let tx = &raw mut STRIP;
            unsafe { tx.write(*frame) };
            tx as u32
        }

        fn stage(&mut self, frame: &[u8; 200]) -> (u32, u32) {
            let tx = &raw mut TX;
            unsafe { tx.write(*frame) };
            (tx as u32, (&raw mut SINK) as u32)
        }

        fn read(&self, addr: usize) -> u32 {
            unsafe { core::ptr::read_volatile(addr as *const u32) }
        }

        fn write(&mut self, addr: usize, value: u32) {
            unsafe { core::ptr::write_volatile(addr as *mut u32, value) }
        }
    }

    pub struct Board(Driver<Mmio>);

    impl Board {
        /// # Safety
        /// Requires exclusive loader handoff on core 0 with interrupts masked, core 1 parked,
        /// 12 MHz XOSC, idle peripherals, no other PLL_SYS users, initialised RAM and the
        /// exclusive timer alarm 0, core 0 GPIO interrupts, and the pin ownership and
        /// electrical limits required by the selected constructor.
        pub unsafe fn run_wired(
            current: u8,
            strip_limit: Option<u8>,
        ) -> Result<core::convert::Infallible, boot::StartupError> {
            let attempt = boot::prepare(&mut Mmio)?;
            boot::arm(&mut Mmio, attempt);
            let board = match strip_limit {
                Some(limit) => unsafe { Self::initialise_with_underglow(current, limit) },
                None => unsafe { Self::initialise(current) },
            }
            .map_err(|_| boot::StartupError::Board)?;
            board.0.run()
        }

        /// # Safety
        /// Requires the same exclusive handoff, clocks and pin ownership as run_wired.
        #[cfg(feature = "shared-spi")]
        pub unsafe fn prepare_bench() -> Result<(), boot::StartupError> {
            let attempt = boot::prepare(&mut Mmio)?;
            boot::arm(&mut Mmio, attempt);
            Ok(())
        }

        /// # Safety
        /// Requires a cabled bench half with clock and watchdog setup, verified radio supply,
        /// exclusive GPIO 24 input, alarm 0 and wake interrupts, and masked IRQs.
        #[cfg(feature = "shared-spi")]
        pub unsafe fn run_monitored(
            self,
            quiet_ms: u32,
            timeout_ms: u32,
        ) -> Result<core::convert::Infallible, Error> {
            self.0
                .try_switch(|half| {
                    Ok(super::shared::Monitored {
                        half,
                        retry: true,
                        startup: crate::coprocessor::Startup::new(0, quiet_ms, timeout_ms),
                    })
                })?
                .run()
        }

        /// # Safety
        /// Requires the same power, pin and clock checks as run_rf and a docked Neuron.
        #[cfg(feature = "dock-budget")]
        pub unsafe fn run_dock(
            mut self,
            storage: &mut crate::dock::Storage,
            address: [u8; 4],
            quiet: u32,
            timeout: u32,
        ) -> Result<core::convert::Infallible, Error> {
            let address = dygma_protocol::rf::Address::new(u32::from_le_bytes(address))
                .ok_or(Error::UnexpectedDevice)?;
            self.0.half.address = Some(address);
            let mut state = super::dock::Session::new(storage.scanner.write(None), quiet, timeout);
            let mut scheduler = self.0.scheduler();
            loop {
                if self.0.dock_cycle(&mut scheduler.clock, &mut state)? {
                    idle::wait_until::<1000>(
                        &mut self.0.matrix.0.regs,
                        scheduler.clock.deadline(1000),
                    );
                }
            }
        }

        /// # Safety
        /// Start uncabled after clock and watchdog setup. Only mixed-budget may probe a Neuron.
        /// Requires verified chip select isolation, exclusive
        /// GPIO 24 input, alarm 0 and wake interrupts, a verified radio supply and masked IRQs.
        #[cfg(feature = "shared-spi")]
        #[cfg_attr(feature = "dock-budget", inline(always))]
        pub unsafe fn run_rf(
            self,
            #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
            storage: &mut crate::dock::Storage,
            address: [u8; 4],
            quiet_ms: u32,
            timeout_ms: u32,
        ) -> Result<core::convert::Infallible, Error> {
            #[cfg(not(all(feature = "dock-budget", feature = "mixed-budget")))]
            let mut half = Half::with_stored_address(self.0.half.side, address);
            let mut board = self.0.try_switch(|_wired| {
                #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
                let half = {
                    let half = storage.half.write(_wired);
                    half.address = dygma_protocol::rf::Address::new(u32::from_le_bytes(address));
                    half
                };
                #[cfg(feature = "mixed-budget")]
                let setup = half.start_link(0, quiet_ms, timeout_ms);
                #[cfg(not(feature = "mixed-budget"))]
                let setup = half.start_radio(0, quiet_ms, timeout_ms);
                setup.ok_or(Error::UnexpectedDevice)
            })?;
            let mut scheduler = board.scheduler();
            #[cfg(all(
                feature = "dock-budget",
                feature = "mixed-budget",
                any(test, target_os = "none")
            ))]
            let mut trace = super::trace::Trace::new(&mut Mmio);
            #[cfg(all(
                feature = "dock-budget",
                feature = "mixed-budget",
                any(test, target_os = "none")
            ))]
            let mut board = board
                .connect_rf(&mut scheduler)
                .inspect_err(|&error| trace.fail(&mut Mmio, error))?;
            #[cfg(not(all(feature = "dock-budget", feature = "mixed-budget")))]
            let mut board = board.connect_rf(&mut scheduler)?;
            #[cfg(feature = "mixed-budget")]
            let mut detector = super::idle::Detector::default();
            #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
            let mut dock =
                super::dock::Session::new(storage.scanner.write(None), quiet_ms, timeout_ms);
            loop {
                #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
                board.traced_cycle(&mut scheduler, &mut detector, &mut dock, &mut trace)?;
                #[cfg(all(feature = "mixed-budget", not(feature = "dock-budget")))]
                board.mixed_cycle(&mut scheduler, &mut detector)?;
                #[cfg(not(feature = "mixed-budget"))]
                board.cycle(&mut scheduler)?;
            }
        }

        /// # Safety
        /// Requires exclusive ownership of Defy half pins, SPI0 and the entire DMA controller, initialised IO and pads,
        /// a running microsecond timer, 48 MHz peripheral clock and a verified LED current limit.
        pub unsafe fn initialise(current: u8) -> Result<Self, Error> {
            Driver::new(Mmio, current).map(Self)
        }

        /// # Safety
        /// Requires the same guarantees as initialise plus exclusive PIO0, a 60 MHz system clock
        /// and verified strip wiring, power sequencing and per-channel limit.
        pub unsafe fn initialise_with_underglow(current: u8, limit: u8) -> Result<Self, Error> {
            let mut driver = Driver::new(Mmio, current)?;
            if !KEYS_ONLY && let Err(error) = driver.matrix.0.enable_strip(limit) {
                driver.matrix.0.set(ENABLE, false);
                return Err(error);
            }
            Ok(Self(driver))
        }

        /// Call frequently between scans. Returns true when SPI and the protocol are idle.
        pub fn poll(&mut self) -> Result<bool, Error> {
            self.0.poll()
        }

        pub fn scan(&mut self, now_ms: u32) -> Result<(), Error> {
            self.0.scan(now_ms)
        }
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
pub use boot::StartupError;
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub use hardware::Board;

#[cfg(test)]
mod tests;
