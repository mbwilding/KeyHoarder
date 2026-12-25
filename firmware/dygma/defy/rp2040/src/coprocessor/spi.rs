//! The coprocessor shares the SPI bus with the Neuron. Only body transfers retain chip select.
mod burst;
use super::{Frame, MAX_FRAME, StartupState};
use crate::radio::{Pipe, Radio, RadioStartup};
use dygma_protocol::Error;

/// About 13 ms at the retry interval.
#[cfg(all(
    feature = "dock-budget",
    feature = "mixed-budget",
    any(test, target_os = "none")
))]
const WAITS: u8 = 100;

#[derive(Debug, PartialEq)]
pub enum Transfer<'a> {
    Idle,
    Blocked,
    Header([u8; 2]),
    WriteBody(&'a [u8]),
    ReadBody(usize),
}

#[derive(Default, PartialEq)]
enum Step {
    #[default]
    Idle,
    Status,
    Request,
    Grant,
    Header,
    Write,
    Confirm,
    Receive {
        retry: bool,
    },
    Reply {
        retry: bool,
    },
    Read(usize),
    Blocked,
}

struct Queued {
    since: u32,
    limit: u32,
    live: bool,
}

pub struct Link {
    step: Step,
    tx: [u8; MAX_FRAME],
    len: usize,
    queued: Option<Queued>,
    lost_grant: Option<u32>,
    ready: bool,
    high: bool,
    retry_idle: bool,
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    waits: u8,
    decoder: burst::Bursts,
}

impl Default for Link {
    fn default() -> Self {
        Self {
            step: Step::Idle,
            tx: [0; MAX_FRAME],
            len: 0,
            queued: None,
            lost_grant: None,
            ready: false,
            high: false,
            retry_idle: false,
            #[cfg(all(
                feature = "dock-budget",
                feature = "mixed-budget",
                any(test, target_os = "none")
            ))]
            waits: 0,
            decoder: burst::Bursts::default(),
        }
    }
}

impl Link {
    pub fn send(&mut self, frame: &Frame<'_>) -> Result<bool, Error> {
        if self.step != Step::Idle || self.decoder.waiting() {
            return Ok(false);
        }
        self.len = frame.encode(&mut self.tx)?.len();
        self.queued = None;
        self.step = Step::Status;
        Ok(true)
    }

    #[cfg(any(not(target_os = "none"), feature = "dock-replay"))]
    pub fn offer_dock(
        &mut self,
        now: u32,
        scanner: &mut crate::dock::Scanner,
    ) -> Result<StartupState, Error> {
        if scanner.restarted() {
            self.withdraw();
            if self.step != Step::Idle || self.decoder.waiting() {
                return Ok(StartupState::Blocked);
            }
            self.lost_grant = None;
            scanner.reconfigure(now);
        }
        if let Some(since) = self.lost_grant.take() {
            scanner.unsent(since);
        }
        let live = self.queued.as_ref().filter(|q| q.live).map(|q| q.since);
        self.expire_queued(now);
        if self.queued.is_none()
            && let Some(since) = live
        {
            scanner.unsent(since);
        }
        let mut sent = Ok(false);
        let state = scanner.service_radio(now, |frame| {
            sent = self.send(&frame);
            sent == Ok(true)
        });
        if sent? {
            let limit = match state {
                StartupState::WaitMs(ms) => ms,
                _ => scanner.timeout_ms(),
            };
            self.queued = Some(Queued {
                since: now,
                limit,
                live: state == StartupState::Ready,
            });
        } else if state == StartupState::Ready
            && self.step == Step::Idle
            && !self.decoder.waiting()
            && let Some(frame) = scanner.battery_request(now)
        {
            self.send(&frame)?;
            self.queued = Some(Queued {
                since: now,
                limit: crate::power::TIMEOUT_MS,
                live: false,
            });
        }
        Ok(state)
    }

    #[cfg(any(not(target_os = "none"), feature = "dock-replay"))]
    pub fn dock_cable(
        &mut self,
        now: u32,
        scanner: &mut crate::dock::Scanner,
        slot: &[u8; dygma_protocol::SLOT_SIZE],
    ) -> Result<bool, Error> {
        let mut sent = Ok(false);
        let handled = scanner.receive_cable(now, slot, |frame| {
            sent = self.send(&frame);
            sent == Ok(true)
        });
        if sent? {
            self.queued = Some(Queued {
                since: now,
                limit: scanner.timeout_ms(),
                live: true,
            });
        }
        handled
    }

    pub fn advance_startup(
        &mut self,
        now: u32,
        setup: &mut RadioStartup<'_>,
    ) -> Result<StartupState, Error> {
        self.offer_setup(now, &mut setup.radio)
    }

    pub(crate) fn offer_setup(
        &mut self,
        now: u32,
        radio: &mut Radio<'_>,
    ) -> Result<StartupState, Error> {
        let mut submitted = Ok(false);
        let state = radio.advance_setup(now, |frame| {
            submitted = self.send(&frame);
            submitted == Ok(true)
        });
        self.track_setup(now, submitted?, state);
        Ok(state)
    }

    #[cfg(any(
        test,
        all(feature = "shared-spi", target_arch = "arm", target_os = "none")
    ))]
    pub(crate) fn probe(
        &mut self,
        now: u32,
        startup: &mut super::Startup,
    ) -> Result<StartupState, Error> {
        let mut submitted = Ok(false);
        let state = startup.advance(now, |frame| {
            submitted = self.send(&frame);
            submitted == Ok(true)
        });
        self.track_setup(now, submitted?, state);
        Ok(state)
    }

    fn track_setup(&mut self, now: u32, submitted: bool, state: StartupState) {
        if submitted && let StartupState::WaitMs(limit) = state {
            self.queued = Some(Queued {
                since: now,
                limit,
                live: false,
            });
        }
    }

    /// Submit after Radio::advance. Data and key reports take priority over telemetry.
    pub fn offer_radio(&mut self, now: u32, radio: &mut Radio<'_>) -> Result<(), Error> {
        if let Some(since) = self.lost_grant.take() {
            radio.lost_grant(since);
        }
        if radio.pipe() == Pipe::Restarted {
            self.offer_setup(now, radio)?;
            return Ok(());
        }
        if self.step != Step::Idle || self.decoder.waiting() || radio.parked {
            return Ok(());
        }
        radio.spi_idle();
        let mut submitted = Ok(false);
        radio.transmit(|frame| {
            submitted = self.send(&frame);
            submitted == Ok(true)
        })?;
        let limit = if submitted? {
            radio.timeout_ms
        } else if let Some(frame) = radio.battery_request(now) {
            self.send(&frame)?;
            crate::power::TIMEOUT_MS
        } else {
            return Ok(());
        };
        self.queued = Some(Queued {
            since: now,
            limit,
            live: true,
        });
        Ok(())
    }

    #[cfg(any(
        test,
        all(feature = "shared-spi", target_arch = "arm", target_os = "none")
    ))]
    pub(crate) fn wired_battery(
        &mut self,
        now: u32,
        half: &mut crate::Half,
    ) -> Result<Option<u32>, Error> {
        if self.step == Step::Blocked {
            let pending = self.queued.is_some();
            self.expire_queued(now);
            if self.high && pending && self.queued.is_none() {
                self.retry();
            }
            half.age_battery(now);
            return Ok(None);
        }
        if self.step != Step::Idle || self.decoder.waiting() {
            return Ok(None);
        }
        if let Some(command) = half.monitor.expired_query(now) {
            self.decoder.discard_reply(command);
        }
        if let Some(frame) = half.battery_request(now) {
            self.send(&frame)?;
            self.queued = Some(Queued {
                since: now,
                limit: crate::power::TIMEOUT_MS,
                live: false,
            });
        }
        Ok(Some(half.battery_wake_in_ms(now)))
    }

    /// Cancel unsent traffic when the cable takes over. Keep setup on the same link.
    pub fn cancel_radio(&mut self) {
        self.lost_grant = None;
        if let Some(queued) = &mut self.queued
            && queued.live
        {
            queued.limit = 0;
            self.withdraw();
        }
    }

    /// Check at a chip select boundary. Complete any transaction already granted.
    pub fn expire_queued(&mut self, now: u32) {
        if let Some(queued) = &self.queued
            && now.wrapping_sub(queued.since) >= queued.limit
        {
            self.withdraw();
        }
    }

    fn withdraw(&mut self) {
        if matches!(self.step, Step::Status | Step::Request | Step::Blocked) {
            self.queued = None;
            self.len = 0;
            if self.step == Step::Request {
                self.step = Step::Status;
            }
        }
    }

    pub fn data_ready(&mut self) {
        if matches!(self.step, Step::Idle | Step::Blocked) {
            self.step = Step::Status;
        } else {
            self.ready = true;
        }
    }

    /// After servicing ready reads, dispatch an isolated restart or return its deadline.
    pub fn settle(&mut self, now: u32, deliver: impl FnOnce(Frame<'_>)) -> Option<u32> {
        if matches!(self.step, Step::Idle | Step::Blocked) {
            self.decoder.settle(now, deliver)
        } else {
            None
        }
    }

    /// Arm the interrupt, sample the level and consume any latched rising edge, in that order.
    /// Keep the interrupt armed until wake. A held level alone must not cause a busy loop.
    pub fn prepare_wait(&mut self, arm: impl FnOnce() -> (bool, bool)) -> bool {
        if !matches!(self.step, Step::Idle | Step::Blocked) {
            return false;
        }
        self.observe_ready(arm());
        matches!(self.step, Step::Idle | Step::Blocked)
    }

    pub(crate) fn observe_ready(&mut self, (high, rising): (bool, bool)) {
        let wake = rising || (high && !self.high);
        self.high = high;
        if wake {
            self.retry_idle = high && self.step == Step::Idle;
            self.data_ready();
        }
    }

    pub fn retry(&mut self) {
        if self.step == Step::Blocked {
            self.step = Step::Status;
        }
    }

    pub fn transfer(&self) -> Transfer<'_> {
        match self.step {
            Step::Idle => Transfer::Idle,
            Step::Blocked => Transfer::Blocked,
            Step::Status | Step::Grant | Step::Confirm | Step::Reply { .. } => {
                Transfer::Header([255; 2])
            }
            Step::Request => Transfer::Header([2, 1]),
            Step::Header => Transfer::Header([self.len as u8 + 2, 3]),
            Step::Write => Transfer::WriteBody(&self.tx[..self.len]),
            Step::Receive { .. } => Transfer::Header([2, 2]),
            Step::Read(len) => Transfer::ReadBody(len),
        }
    }

    /// Supply one completed transfer. Discard the session on a bus error or timeout.
    pub fn complete(&mut self, rx: &[u8], deliver: impl FnMut(Frame<'_>)) -> Result<(), Error> {
        let result = self.advance(rx, deliver);
        if result.is_err() {
            self.reset_session();
        }
        result
    }

    pub(crate) fn reset_session(&mut self) {
        let high = self.high;
        *self = Self::default();
        self.high = high;
    }

    fn advance(&mut self, rx: &[u8], deliver: impl FnMut(Frame<'_>)) -> Result<(), Error> {
        match self.step {
            Step::Idle | Step::Blocked => return Err(Error::UnexpectedCommand),
            Step::Write => {
                if rx.len() != self.len {
                    return Err(Error::InvalidLength);
                }
                self.step = Step::Confirm;
                return Ok(());
            }
            Step::Read(n) => {
                if rx.len() != n {
                    return Err(Error::InvalidLength);
                }
                self.step = self.after_read();
                return self.decoder.receive(rx, deliver);
            }
            _ => (),
        }
        self.header(rx)
    }

    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(crate) fn waiting(&self) -> bool {
        self.waits != 0
    }

    /// Fault group for the run record.
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(crate) fn phase(&self) -> u32 {
        match self.step {
            Step::Header | Step::Confirm => 13,
            Step::Receive { .. } | Step::Reply { .. } => 14,
            Step::Read(_) | Step::Write => 12,
            _ => 11,
        }
    }

    /// A blank header means the radio was not ready, so nothing was exchanged. Ask again.
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    fn wait(&mut self, rx: &[u8]) -> bool {
        let step = match (&self.step, rx) {
            (_, [255, 255]) | (Step::Grant, [2, 0x83]) | (Step::Confirm, [2, 0x84]) => None,
            (Step::Status | Step::Grant, [2, 0x81]) => Some(Step::Status),
            _ => {
                self.waits = 0;
                return false;
            }
        };
        if self.waits == WAITS {
            return false;
        }
        self.waits += 1;
        if let Some(step) = step {
            self.step = step;
        }
        true
    }

    #[inline(never)]
    fn header(&mut self, rx: &[u8]) -> Result<(), Error> {
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        if self.wait(rx) {
            return Ok(());
        }
        let [len, status] = *rx else {
            return Err(Error::InvalidLength);
        };
        let retry_idle = core::mem::take(&mut self.retry_idle);
        self.step = match (&self.step, status) {
            (Step::Reply { .. }, 3) if (3..=MAX_FRAME + 2).contains(&usize::from(len)) => {
                Step::Read(usize::from(len) - 2)
            }
            (Step::Reply { .. }, 3) => return Err(Error::InvalidLength),
            _ if len != 2 => return Err(Error::InvalidLength),
            (Step::Reply { retry: false }, 0x85) => Step::Receive { retry: true },
            (Step::Reply { .. }, 0x82) => self.after_read(),
            (Step::Status, 0x80 | 0x82 | 0x85) if self.len > 0 => Step::Request,
            (Step::Status, 0x85) => Step::Receive { retry: false },
            // The radio can preload idle before it raises ready.
            (Step::Status, 0x82) if retry_idle && self.high && !self.ready => Step::Status,
            (Step::Status, 0x80 | 0x82) => self.after_read(),
            (Step::Status, 0x83 | 0x84) | (Step::Grant, 0x84) => {
                if core::mem::take(&mut self.ready) {
                    Step::Status
                } else {
                    Step::Blocked
                }
            }
            (Step::Request, 1..=254) => Step::Grant,
            (Step::Grant, 0x80) => Step::Header,
            (Step::Grant | Step::Confirm, 0x82 | 0x85) => {
                if self.step == Step::Grant
                    && let Some(queued) = &self.queued
                    && queued.live
                {
                    self.lost_grant = Some(queued.since);
                }
                self.len = 0;
                self.queued = None;
                if status == 0x85 {
                    Step::Receive { retry: false }
                } else {
                    self.after_read()
                }
            }
            (Step::Header, 0x80 | 0x82 | 0x85) => Step::Write,
            (Step::Confirm, 0x80 | 0x83) => {
                self.len = 0;
                self.queued = None;
                Step::Status
            }
            (Step::Receive { retry }, 1..=254) => Step::Reply { retry: *retry },
            _ => return Err(Error::UnexpectedCommand),
        };
        Ok(())
    }

    fn after_read(&mut self) -> Step {
        if core::mem::take(&mut self.ready) {
            Step::Status
        } else {
            Step::Idle
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(link: &mut Link, len: u8) -> Result<(), Error> {
        for header in [[2, 0x85], [2, 0x85], [len, 3]] {
            link.complete(&header, |_| panic!())?;
        }
        Ok(())
    }

    #[test]
    fn failed_transfer_does_not_rearm_a_held_ready_level() {
        let mut link = Link::default();
        assert!(!link.prepare_wait(|| (true, false)));
        assert!(link.complete(&[2, 0], |_| panic!()).is_err());
        assert!(link.prepare_wait(|| (true, false)));
        assert!(!link.prepare_wait(|| (true, true)));
        link.reset_session();
        assert!(link.prepare_wait(|| (true, false)));
        assert!(link.prepare_wait(|| (false, false)));
        assert!(!link.prepare_wait(|| (true, false)));
    }

    #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
    #[test]
    fn a_radio_that_is_not_ready_is_asked_again_within_a_limit() {
        let mut link = Link::default();
        let frame = Frame {
            command: 1,
            payload: &[],
        };
        assert!(link.send(&frame).unwrap());
        for (request, answer) in [
            ([255, 255], [2, 0x81]),
            ([255, 255], [2, 0x82]),
            ([2, 1], [2, 0x82]),
            ([255, 255], [2, 0x83]),
            ([255, 255], [2, 0x81]),
            ([255, 255], [2, 0x82]),
            ([2, 1], [2, 0x82]),
            ([255, 255], [2, 0x80]),
        ] {
            assert_eq!(link.transfer(), Transfer::Header(request));
            link.complete(&answer, |_| panic!()).unwrap();
        }
        for n in 0..=WAITS {
            assert!(matches!(link.transfer(), Transfer::Header([10, 3])));
            assert_eq!(link.complete(&[255; 2], |_| panic!()).is_err(), n == WAITS);
        }
        assert_eq!(link.transfer(), Transfer::Idle);
    }

    #[test]
    fn only_a_notification_or_output_starts_a_transaction() {
        let mut link = Link::default();
        link.retry();
        assert_eq!(link.transfer(), Transfer::Idle);
        link.data_ready();
        reply(&mut link, 12).unwrap();
        assert_eq!(link.transfer(), Transfer::ReadBody(10));
        link.data_ready();
        link.data_ready();
        let mut count = 0;
        link.complete(&[68, 83, 2, 128, 10, 0, 0, 0, 0x93, 0x0a], |frame| {
            assert_eq!(
                frame,
                Frame {
                    command: 0x8002,
                    payload: &[0, 0]
                }
            );
            count += 1;
        })
        .unwrap();
        assert_eq!(count, 1);
        assert_eq!(link.transfer(), Transfer::Header([255; 2]));
        link.complete(&[2, 0x82], |_| panic!()).unwrap();
        assert_eq!(link.transfer(), Transfer::Idle);
    }

    #[test]
    fn held_ready_checks_busy_once_after_battery_deadline_across_wrap() {
        let start = u32::MAX - 100;
        let limit = crate::power::TIMEOUT_MS;
        for high in [false, true] {
            let mut half = crate::Half::with_stored_address(dygma_protocol::Side::Left, [1; 4]);
            let mut link = Link {
                high,
                ..Link::default()
            };
            link.wired_battery(start, &mut half).unwrap();
            for status in [0x82, 0x82, 0x84] {
                link.complete(&[2, status], |_| panic!()).unwrap();
            }
            link.wired_battery(start.wrapping_add(limit - 1), &mut half)
                .unwrap();
            assert_eq!(link.transfer(), Transfer::Blocked);
            link.wired_battery(start.wrapping_add(limit), &mut half)
                .unwrap();
            assert_eq!(link.len, 0);
            if high {
                assert_eq!(link.transfer(), Transfer::Header([255; 2]));
                link.complete(&[2, 0x84], |_| panic!()).unwrap();
            }
            link.wired_battery(start.wrapping_add(4000), &mut half)
                .unwrap();
            assert_eq!(link.transfer(), Transfer::Blocked);
            link.observe_ready((high, true));
            assert_eq!(link.transfer(), Transfer::Header([255; 2]));
            link.complete(&[2, 0x80], |_| panic!()).unwrap();
            assert_eq!(link.transfer(), Transfer::Idle);
        }
    }

    #[test]
    fn only_an_unrequested_write_expires_across_clock_wrap() {
        use crate::Half;
        use dygma_protocol::Side;
        for stage in 0..=5 {
            let mut half = Half::with_stored_address(Side::Left, [1; 4]);
            let start = u32::MAX - 2;
            let mut setup = half.start_radio(start, 0, 5).unwrap();
            let mut link = Link::default();
            assert_eq!(
                link.advance_startup(start, &mut setup),
                Ok(StartupState::WaitMs(5))
            );
            for status in [0x82, 0x82, 0x80, 0x80, 0x83].into_iter().take(stage) {
                if matches!(link.transfer(), Transfer::WriteBody(_)) {
                    link.complete(&[0; 8], |_| panic!()).unwrap();
                }
                link.complete(&[2, status], |_| panic!()).unwrap();
            }
            link.expire_queued(1);
            let before = link.transfer();
            let expected = match stage {
                0 | 5 => Transfer::Header([255; 2]),
                1 => Transfer::Header([2, 1]),
                2 => Transfer::Header([255; 2]),
                3 => Transfer::Header([10, 3]),
                _ => Transfer::WriteBody(&[68, 83, 1, 0, 8, 0, 0x4c, 0x68]),
            };
            assert_eq!(before, expected);
            link.expire_queued(2);
            if stage < 2 || stage == 5 {
                assert_eq!(link.transfer(), Transfer::Header([255; 2]));
                link.complete(&[2, 0x85], |_| panic!()).unwrap();
                assert_eq!(link.transfer(), Transfer::Header([2, 2]));
            } else {
                assert_eq!(link.transfer(), expected);
                assert_eq!(link.len, 8);
            }
        }
    }

    #[test]
    fn no_retry_after_an_uncertain_write() {
        let mut link = Link::default();
        let query = || Frame {
            command: 4,
            payload: &[],
        };
        assert!(link.send(&query()).unwrap());
        for status in [0x82, 0x82, 0x84] {
            link.complete(&[2, status], |_| panic!()).unwrap();
        }
        assert_eq!(link.transfer(), Transfer::Blocked);
        assert!(!link.send(&query()).unwrap());
        link.retry();
        for status in [0x82, 0x82, 0x80, 0x80] {
            link.complete(&[2, status], |_| panic!()).unwrap();
        }
        assert_eq!(
            link.transfer(),
            Transfer::WriteBody(query().encode(&mut [0; 8]).unwrap())
        );
        link.complete(&[0; 8], |_| panic!()).unwrap();
        assert_eq!(
            link.complete(&[2, 0x81], |_| panic!()),
            Err(Error::UnexpectedCommand)
        );
        link.retry();
        assert_eq!(link.transfer(), Transfer::Idle);
    }

    #[test]
    fn repeated_ready_without_a_reply_body_cannot_spin() {
        let mut link = Link::default();
        link.data_ready();
        for _ in 0..4 {
            link.complete(&[2, 0x85], |_| panic!()).unwrap();
        }
        assert_eq!(
            link.complete(&[2, 0x85], |_| panic!()),
            Err(Error::UnexpectedCommand)
        );
        assert_eq!(link.transfer(), Transfer::Idle);
    }

    #[test]
    fn every_spi_length_is_checked_before_reading() {
        for len in 0..=255 {
            let mut link = Link::default();
            link.data_ready();
            let result = reply(&mut link, len);
            if (3..=74).contains(&len) {
                result.unwrap();
                assert_eq!(link.transfer(), Transfer::ReadBody(len as usize - 2));
                assert_eq!(link.complete(&[], |_| panic!()), Err(Error::InvalidLength));
            } else {
                assert_eq!(result, Err(Error::InvalidLength));
            }
            assert_eq!(link.transfer(), Transfer::Idle);
        }
    }
}
