use super::{
    Cable, Driver, Error, IO, Pins, REARM_US, Registers, SIO, Step, TIMER, boot::Schedule,
};

const ALARM: usize = 0x4005_4010;
const ARMED: usize = 0x4005_4020;
const INTR: usize = 0x4005_4034;
const INTE: usize = 0x4005_4038;
const GPIO_ENABLE: usize = IO + 0x100;
const NVIC_ENABLE: usize = 0xe000_e100;
const NVIC_CLEAR: usize = 0xe000_e280;
const WAKE_IRQS: u32 = 1 | (1 << 11) | (1 << 13);
const ROWS: u32 = 0x1f00;
const COLUMN_LOW: u32 = 0x1111_1111;

pub(super) trait Wait: Registers {
    fn wait(&mut self);
}

pub(super) struct Scheduler {
    pub(super) clock: Schedule,
    watching: bool,
    pub(super) pressed: bool,
}

pub(super) fn wait_until<const MAX_US: u32>(regs: &mut impl Wait, deadline: u32) {
    regs.write(ALARM, deadline);
    // The alarm can expire between programming it and entering WFI. PRIMASK stays set.
    if (1..=MAX_US).contains(&deadline.wrapping_sub(regs.read(TIMER))) {
        regs.wait();
    }
    regs.write(ARMED, 1);
    regs.write(INTR, 1);
    regs.write(NVIC_CLEAR, WAKE_IRQS);
}

impl<R: Wait, H: Cable> Driver<R, H> {
    fn watch_columns(port: &mut super::Port<R>, watch: bool) {
        if watch {
            port.regs.write(SIO + 24, ROWS);
            port.regs.write(GPIO_ENABLE, COLUMN_LOW);
        } else {
            port.regs.write(GPIO_ENABLE, 0);
            port.regs.write(SIO + 20, ROWS);
            port.regs.write(NVIC_CLEAR, 1 << 13);
            port.delay_us(2);
        }
    }

    pub(super) fn scheduler(&mut self) -> Scheduler {
        let regs = &mut self.matrix.0.regs;
        regs.write(GPIO_ENABLE, 0);
        regs.write(ARMED, 1);
        regs.write(INTR, 1);
        regs.write(INTE, 1);
        regs.write(NVIC_CLEAR, WAKE_IRQS);
        regs.write(NVIC_ENABLE, WAKE_IRQS);
        Scheduler {
            clock: Schedule::new(regs.read(TIMER)),
            watching: false,
            pressed: false,
        }
    }

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    pub(super) fn run(mut self) -> ! {
        let mut scheduler = self.scheduler();
        loop {
            let _ = self.cycle(&mut scheduler);
        }
    }

    pub(super) fn cycle(&mut self, scheduler: &mut Scheduler) -> Result<(), Error> {
        #[cfg(any(test, feature = "shared-spi"))]
        if let Some(result) = H::wireless(self, scheduler) {
            return result;
        }
        let clock = &mut scheduler.clock;
        let tick = clock.scan_due(&self.matrix.0.regs);
        let pressed = core::mem::take(&mut scheduler.pressed);
        if pressed {
            Self::watch_columns(&mut self.matrix.0, false);
            scheduler.watching = false;
        }
        if tick.is_some() || pressed {
            if !scheduler.watching {
                let rows = self.matrix.sample();
                let half = self.half.cable();
                half.scan_cable(clock.now_ms(), rows);
                if rows == [0; 5] && half.keys.stable == rows {
                    Self::watch_columns(&mut self.matrix.0, true);
                    scheduler.watching = true;
                }
            }
            if let Some(now) = tick {
                self.due = Some(now);
                clock.feed(&mut self.matrix.0.regs);
            }
        }
        let progress = self.poll_at(clock.now_ms());
        let idle = progress.unwrap_or(false);
        let result = progress.map(|_| ());
        #[cfg(any(test, feature = "shared-spi"))]
        let radio_ms = {
            result?;
            if self.matrix.0.shift.is_some() {
                return result;
            }
            self.radio.watch_ready(
                &mut self.matrix.0.regs,
                self.half.watch_ready(clock.now_ms()),
            );
            let pending = self.settle_radio(clock.now_ms())?;
            let wake = self
                .half
                .schedule_radio(clock.now_ms(), &mut self.radio.link)?;
            if self.pending.is_none() && self.radio.ready() && !self.key_priority() {
                return result;
            }
            pending.into_iter().chain(wake).min()
        };
        let port = &mut self.matrix.0;
        let half = self.half.cable();
        let deadline = if idle {
            let extended = half.lights.asleep;
            #[cfg(feature = "keys-only")]
            let extended = extended || half.quiet;
            clock.deadline(if scheduler.watching && extended {
                8000
            } else {
                1000
            })
        } else if self.pending.is_some() || (matches!(half.step, Step::Idle) && self.due.is_none())
        {
            clock.deadline(1000)
        } else if !matches!(half.step, Step::Idle)
            && port.shift.is_none()
            && let Some(last) = port.released
        {
            let rearm = last.wrapping_add(REARM_US);
            let scan = clock.deadline(1000);
            if rearm.wrapping_sub(scan) as i32 > 0 {
                scan
            } else {
                rearm
            }
        } else {
            return result;
        };
        #[cfg(any(test, feature = "shared-spi"))]
        let deadline = if let Some(ms @ 0..=8) = radio_ms
            && let radio = clock.deadline(ms * 1000)
            && (radio.wrapping_sub(deadline) as i32) < 0
        {
            radio
        } else {
            deadline
        };
        wait_until::<8000>(&mut port.regs, deadline);
        scheduler.pressed = scheduler.watching && port.levels() as u8 != 0xff;
        result
    }
}

#[cfg(any(test, feature = "shared-spi"))]
impl<R: Wait, H: Cable> Driver<R, H> {
    fn wireless_tick(&mut self, clock: &mut Schedule) -> bool {
        self.due = None;
        let due = clock.scan_due(&self.matrix.0.regs).is_some();
        if due {
            clock.feed(&mut self.matrix.0.regs);
        }
        due
    }

    fn service_radio<const PROBE: bool>(&mut self, now: u32) -> Result<(), Error> {
        let free = self.poll_pwm()?;
        let port = &mut self.matrix.0;
        if !self.radio.active() {
            if port.shift.is_some() {
                return Err(Error::UnexpectedCommand);
            }
            let enabled = self.half.watch_ready(now);
            self.radio.watch_ready(&mut port.regs, enabled);
            if !enabled {
                return Ok(());
            }
            self.radio.link.expire_queued(now);
        }
        if free && self.radio.ready() {
            let result = self
                .radio
                .service_with::<PROBE>(port, |frame| self.half.radio_event(now, frame));
            #[cfg(any(
                test,
                all(feature = "dock-budget", target_arch = "arm", target_os = "none")
            ))]
            if result.is_err() {
                #[cfg(all(
                    feature = "dock-budget",
                    feature = "mixed-budget",
                    any(test, target_os = "none")
                ))]
                self.half.note_transport(self.radio.fault);
            }
            #[cfg(any(
                test,
                all(feature = "dock-budget", target_arch = "arm", target_os = "none")
            ))]
            if result.is_err() && self.half.contain_fault() {
                self.radio.link.reset_session();
                return Ok(());
            }
            result?;
        }
        Ok(())
    }

    fn wireless_wait(&mut self, scheduler: &mut Scheduler, in_ms: Option<u32>, strip_idle: bool) {
        let clock = &scheduler.clock;
        let mut delay = clock.watchdog_in_ms();
        if let Some(ms) = in_ms {
            delay = delay.min(ms);
        }
        if !strip_idle || self.pending.is_some() {
            delay = delay.min(1);
        }
        if delay > 0 {
            let port = &mut self.matrix.0;
            wait_until::<100_000>(&mut port.regs, clock.deadline(delay * 1000));
            scheduler.pressed = scheduler.watching && port.levels() as u8 != 0xff;
        }
    }
}

#[cfg(any(test, feature = "shared-spi"))]
impl<'a, R: Wait> Driver<R, crate::radio::RadioStartup<'a>> {
    #[cfg_attr(
        all(feature = "mixed-budget", not(feature = "dock-budget")),
        inline(never)
    )]
    #[cfg_attr(feature = "dock-budget", inline(always))]
    pub(super) fn connect_rf(
        mut self,
        scheduler: &mut Scheduler,
    ) -> Result<Driver<R, crate::radio::Radio<'a>>, Error> {
        if self.half.on_cable() {
            return Err(Error::UnexpectedCommand);
        }
        while self.half.radio.paired() && self.half.outcome().is_none() {
            self.startup_cycle(scheduler)?;
        }
        self.try_switch(|setup| {
            #[cfg(any(test, feature = "mixed-budget"))]
            let radio = setup.finish_or_wired();
            #[cfg(not(any(test, feature = "mixed-budget")))]
            let radio = setup.finish();
            radio.ok_or(Error::UnexpectedDevice)
        })
    }

    pub(super) fn startup_cycle(&mut self, scheduler: &mut Scheduler) -> Result<(), Error> {
        use crate::coprocessor::StartupState;

        let tick = self.wireless_tick(&mut scheduler.clock);
        let now = scheduler.clock.now_ms();
        if scheduler.watching {
            Self::watch_columns(&mut self.matrix.0, false);
            scheduler.watching = false;
            scheduler.pressed = false;
        }
        if tick {
            self.half.track_held(now, || self.matrix.sample());
        }
        self.service_radio::<{ cfg!(any(test, feature = "mixed-budget")) }>(now)?;
        if self.radio.active() {
            return Ok(());
        }
        let pending = self.settle_radio(now)?;
        let state = self.radio.link.advance_startup(now, &mut self.half)?;
        if !matches!(state, StartupState::WaitMs(_) | StartupState::Blocked)
            || (self.radio.ready() && self.pending.is_none())
        {
            return Ok(());
        }
        let strip_idle = self.matrix.0.poll_strip(self.half.lights())?;
        let mut wake = self.half.wake_in_ms(now);
        if self.half.tracking_held() {
            wake = Some(1);
        }
        self.wireless_wait(scheduler, pending.into_iter().chain(wake).min(), strip_idle);
        Ok(())
    }
}

#[cfg(any(test, feature = "shared-spi"))]
impl<R: Wait> Driver<R, crate::radio::Radio<'_>> {
    pub(super) fn wireless_cycle(&mut self, scheduler: &mut Scheduler) -> Result<(), Error> {
        let tick = self.wireless_tick(&mut scheduler.clock);
        let now = scheduler.clock.now_ms();
        let pressed = core::mem::take(&mut scheduler.pressed)
            || (tick && scheduler.watching && self.matrix.0.levels() as u8 != 0xff);
        self.half.advance(now, pressed, || {
            if scheduler.watching {
                Self::watch_columns(&mut self.matrix.0, false);
                scheduler.watching = false;
            }
            self.matrix.sample()
        });
        if !scheduler.watching && self.half.watch_columns() {
            Self::watch_columns(&mut self.matrix.0, true);
            scheduler.watching = true;
        }
        self.service_radio::<false>(now)?;
        if self.radio.active() {
            return Ok(());
        }
        let pending = self.settle_radio(now)?;
        if self.pending.is_none() {
            #[cfg(any(
                test,
                all(feature = "dock-budget", target_arch = "arm", target_os = "none")
            ))]
            if self.half.retry_cold_start(now) == Some(0) {
                self.radio.link.reset_session();
            }
            self.radio.link.offer_radio(now, &mut self.half)?;
            if self.radio.ready() {
                return Ok(());
            }
            if !self.half.holding_lights()
                && (self.half.repaint().is_some() || self.displayed.is_none())
            {
                if let Some(strip) = &mut self.matrix.0.strip {
                    strip.refresh();
                }
                self.paint(self.half.lights().key_buffer())?;
            }
        }
        if self.half.holding_lights()
            && let Some(strip) = &mut self.matrix.0.strip
        {
            strip.cancel_refresh();
        }
        let strip_idle = self.matrix.0.poll_strip(self.half.lights())?;
        let can_send = pending.is_none()
            && self.pending.is_none()
            && self.radio.link.transfer() == crate::coprocessor::spi::Transfer::Idle;
        let wake = self.half.wake(now, can_send);
        self.wireless_wait(
            scheduler,
            pending.into_iter().chain(wake.in_ms).min(),
            strip_idle,
        );
        Ok(())
    }
}

#[cfg(any(test, feature = "mixed-budget"))]
#[derive(Default)]
pub(super) struct Detector {
    last_probe: Option<u32>,
    header: [u8; 2],
    confirm: bool,
    last_online: u32,
    failures: u8,
}

#[cfg(any(test, feature = "mixed-budget"))]
impl Detector {
    // Coalesce probes with the 100 ms watchdog wake, allowing for SPI jitter.
    const PROBE_INTERVAL_US: u32 = 95_000;
}

#[cfg(any(test, feature = "mixed-budget"))]
impl<R: Wait> Driver<R, crate::radio::Radio<'_>> {
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(super) fn traced_cycle(
        &mut self,
        scheduler: &mut Scheduler,
        detector: &mut Detector,
        dock: &mut super::dock::Session,
        trace: &mut super::trace::Trace,
    ) -> Result<(), Error> {
        if let Err(error) = self.auto_cycle(scheduler, detector, dock) {
            trace.fail(&mut self.matrix.0.regs, error);
            // Drop a docked session through its usual loss path.
            if dock.scanner.is_some() {
                dock.misses = 3;
            }
            self.recover(scheduler.clock.now_ms())?;
        }
        if dock.scanner.is_some() {
            trace.docked = Some(dock.record.words());
        } else {
            trace.update(
                &mut self.matrix.0.regs,
                scheduler.clock.now_ms(),
                &mut self.half,
            );
        }
        Ok(())
    }

    /// Release the shared bus after a driver error. The strip stays off until a restart.
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(super) fn recover(&mut self, now: u32) -> Result<(), Error> {
        self.matrix.0.shift = None;
        self.matrix.0.release_bus()?;
        self.radio.abandon();
        self.pending = None;
        self.displayed = None;
        self.due = None;
        self.half.recover(now);
        Ok(())
    }

    #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
    pub(super) fn auto_cycle(
        &mut self,
        scheduler: &mut Scheduler,
        detector: &mut Detector,
        dock: &mut super::dock::Session,
    ) -> Result<(), Error> {
        if dock.scanner.is_none() {
            self.mixed_cycle(scheduler, detector)?;
            if self.half.parked
                && self.half.cable().dock_probe
                && !self.radio.active()
                && self.matrix.0.shift.is_none()
            {
                if scheduler.watching {
                    Self::watch_columns(&mut self.matrix.0, false);
                    scheduler.watching = false;
                }
                scheduler.pressed = false;
                let half = self.half.cable();
                half.dock_probe = false;
                dock.join(half, scheduler.clock.now_ms())?;
                self.radio.link.reset_session();
                self.due = None;
            }
            return Ok(());
        }
        let idle = dock.misses < 3 && self.dock_cycle(&mut scheduler.clock, dock)?;
        if dock.misses >= 3 {
            dock.record.exit();
            let scanner = dock.scanner.take().unwrap();
            let keys = scanner.local.half.keys;
            self.radio.link.reset_session();
            self.half.leave_dock(scheduler.clock.now_ms(), keys)?;
            self.due = None;
            self.displayed = None;
            *detector = Detector {
                last_probe: Some(self.matrix.0.regs.read(TIMER)),
                ..Default::default()
            };
        } else if idle {
            wait_until::<1000>(&mut self.matrix.0.regs, scheduler.clock.deadline(1000));
        }
        Ok(())
    }

    #[inline(never)]
    pub(super) fn mixed_cycle(
        &mut self,
        scheduler: &mut Scheduler,
        detector: &mut Detector,
    ) -> Result<(), Error> {
        let port = &mut self.matrix.0;
        let now = port.regs.read(TIMER);
        if self.half.parked {
            self.radio.wired_error = false;
            let result = self.cycle(scheduler);
            let failed = self.radio.wired_error;
            if failed {
                detector.failures += 1;
            } else {
                result?;
                if self.half.cable().online() {
                    detector.failures = 0;
                    detector.last_online = now;
                    return Ok(());
                }
            }
            if (detector.failures >= 3
                || (failed && self.half.cable().retries == crate::BUSY_RETRIES)
                || now.wrapping_sub(detector.last_online) >= crate::HANDSHAKE_MS * 1000)
                && self.matrix.0.shift.is_none()
                && self.pending.is_none()
            {
                self.half.cable().restart_link();
                self.half.resume_link(scheduler.clock.now_ms(), true)?;
                self.due = None;
                detector.last_probe = Some(now);
            }
            return Ok(());
        }
        if self.radio.active() {
            return self.wireless_cycle(scheduler);
        }
        if port.shift.is_none() {
            if self.radio.ready()
                || self.pending.is_some()
                || scheduler.pressed
                || self.half.quiet(scheduler.clock.now_ms())
                || (!detector.confirm
                    && detector
                        .last_probe
                        .is_some_and(|t| now.wrapping_sub(t) < Detector::PROBE_INTERVAL_US))
            {
                return self.wireless_cycle(scheduler);
            }
            if let Some(last) = port.released
                && now.wrapping_sub(last) < REARM_US
            {
                wait_until::<100_000>(&mut port.regs, last.wrapping_add(REARM_US));
                scheduler.pressed = scheduler.watching && port.levels() as u8 != 0xff;
                return Ok(());
            }
            detector.header = [255; 2];
        }
        let valid = match port.transfer(super::NEURON, &mut detector.header) {
            Ok(false) => return Ok(()),
            Ok(true) => matches!(detector.header, [2, 0x80 | 0x82 | 0x83 | 0x85]),
            Err(Error::Truncated) => false,
            Err(err) => return Err(err),
        };
        detector.last_probe = Some(now);
        if valid && detector.confirm {
            detector.failures = 0;
            detector.confirm = false;
            detector.last_online = now;
            self.half.cable().started = scheduler.clock.now_ms();
        } else {
            detector.confirm = valid;
        }
        Ok(())
    }
}
