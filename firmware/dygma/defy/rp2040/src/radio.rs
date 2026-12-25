//! Half end of the RF link.
use crate::{
    Half, Lights, Outgoing, Phase, Step,
    coprocessor::{APP_STATUS, DEVICE_ADDRESS, Frame, RESTARTED, Startup, StartupState},
};
use dygma_protocol::{Error, MAX_RF_SIZE, Packet, ROWS, Side, rf};

pub(super) const DATA_READY: u16 = 0x4011;
pub(super) const PIPE_UP: u16 = 0x4012;
pub(super) const PIPE_DOWN: u16 = 0x4013;
const KEY_RECOVERY_MS: u32 = 3;
const LIGHT_HOLD_MS: u32 = 150;
#[cfg(any(
    test,
    all(feature = "dock-budget", target_arch = "arm", target_os = "none")
))]
const RETRIES: u8 = 8;
#[cfg(any(
    test,
    all(feature = "dock-budget", target_arch = "arm", target_os = "none")
))]
const STABLE_MS: u32 = 10_000;

pub(super) fn battery_frame(command: u16) -> bool {
    matches!(command & 0x3fff, 0x21 | 0x22 | 0x25)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pipe {
    Down,
    Up,
    AwaitingRelease,
    TimedOut,
    Rejected(u16),
    Releasing,
    NeedsStartup,
    Restarted,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Wake {
    pub watch_columns: bool,
    pub in_ms: Option<u32>,
}

#[derive(Clone, Copy)]
enum Pending {
    Drain,
    Ungranted,
    Read { retry: bool },
    Write(Outgoing),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    Idle,
    Ready,
    Deferred(u32),
    Unconfirmed,
    Retry,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Drain {
    Release,
    Status,
    Address,
    Version,
    VersionBusy,
    FinalStatus,
}

#[derive(Clone, Copy)]
enum Refresh {
    First(u32),
    Final(u32),
}

enum Rejoin {
    Idle,
    Probe,
    Waiting(u32),
    OnInput,
}

struct RejoinWindow {
    since: u32,
    report: rf::Handover,
}

pub struct Radio<'a> {
    half: &'a mut Half,
    pub(super) parked: bool,
    input: [u8; MAX_RF_SIZE],
    len: usize,
    keys: heapless::Deque<rf::KeyReport, 8>,
    alternate: [u8; ROWS],
    session: Option<rf::Session>,
    refresh: Option<Refresh>,
    // Allow fresh edges to queue while the live RF pipe completes its handshake.
    handover: Option<RejoinWindow>,
    connect: bool,
    rejoin: Rejoin,
    last_scan: Option<u32>,
    #[cfg(all(feature = "mixed-budget", feature = "dock-budget"))]
    search_started: Option<u32>,
    light_hold: Option<u32>,
    pipe: Pipe,
    read: Read,
    drain: Option<Drain>,
    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    retries: u8,
    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    faulted: bool,
    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    retried: u32,
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(super) seen: u16,
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    /// Kind in bits 16 to 19 above the frame or status.
    pub(super) first_fault: u32,
    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    retry_from: Option<u32>,
    device_address: [u8; 6],
    quiet_ms: u32,
    startup: Startup,
    pending: Option<(u32, Pending)>,
    pub(super) timeout_ms: u32,
    now: u32,
}

pub struct RadioStartup<'a> {
    pub(super) radio: Radio<'a>,
}

impl Half {
    fn scan_radio(&mut self, now: u32, rows: [u8; ROWS]) {
        self.keys.scan_with(now, rows, crate::RF_SETTLE_MS);
        for (held, row) in self.handover_held.iter_mut().zip(self.keys.stable) {
            *held &= row;
        }
    }

    pub fn start_radio(
        &mut self,
        now_ms: u32,
        quiet_ms: u32,
        timeout_ms: u32,
    ) -> Option<RadioStartup<'_>> {
        self.address?;
        self.start_link(now_ms, quiet_ms, timeout_ms)
    }

    pub(super) fn start_link(
        &mut self,
        now_ms: u32,
        quiet_ms: u32,
        timeout_ms: u32,
    ) -> Option<RadioStartup<'_>> {
        if timeout_ms == 0 || self.phase != Phase::Start || !matches!(self.step, Step::Idle) {
            return None;
        }
        let mut startup = Startup::new(now_ms, quiet_ms, timeout_ms);
        startup.radio = self.address.map(|address| (self.side, address));
        Some(RadioStartup {
            radio: Radio {
                parked: false,
                half: self,
                input: [0; MAX_RF_SIZE],
                len: 0,
                keys: heapless::Deque::new(),
                alternate: [u8::MAX; ROWS],
                session: None,
                refresh: None,
                handover: None,
                connect: false,
                rejoin: Rejoin::Idle,
                last_scan: None,
                #[cfg(all(feature = "mixed-budget", feature = "dock-budget"))]
                search_started: None,
                light_hold: None,
                pipe: Pipe::Down,
                read: Read::Idle,
                drain: None,
                device_address: [0; 6],
                #[cfg(any(
                    test,
                    all(feature = "dock-budget", target_arch = "arm", target_os = "none")
                ))]
                retries: RETRIES,
                #[cfg(any(
                    test,
                    all(feature = "dock-budget", target_arch = "arm", target_os = "none")
                ))]
                faulted: false,
                #[cfg(any(
                    test,
                    all(feature = "dock-budget", target_arch = "arm", target_os = "none")
                ))]
                retried: now_ms,
                #[cfg(all(
                    feature = "dock-budget",
                    feature = "mixed-budget",
                    any(test, target_os = "none")
                ))]
                seen: 0,
                #[cfg(all(
                    feature = "dock-budget",
                    feature = "mixed-budget",
                    any(test, target_os = "none")
                ))]
                first_fault: 0,
                #[cfg(any(
                    test,
                    all(feature = "dock-budget", target_arch = "arm", target_os = "none")
                ))]
                retry_from: None,
                pending: None,
                timeout_ms,
                now: now_ms,
                quiet_ms,
                startup,
            },
        })
    }
}

impl<'a> RadioStartup<'a> {
    pub fn quiet(&self, now_ms: u32) -> bool {
        self.radio.quiet(now_ms)
    }

    pub fn outcome(&self) -> Option<StartupState> {
        self.radio.startup.outcome()
    }

    pub fn on_cable(&self) -> bool {
        self.radio.parked
    }

    pub fn lights(&self) -> &Lights {
        self.radio.lights()
    }

    /// Continue setup in the background while the cable owns the matrix and lights.
    pub fn cable(&mut self) -> &mut Half {
        self.radio.cable()
    }

    /// Return matrix ownership to startup if the cable drops before setup finishes.
    pub fn resume(&mut self, now: u32) -> Result<(), Error> {
        self.radio.refresh_address();
        self.radio.resume(now)
    }

    /// During startup sample once per millisecond while a cable key remains down.
    pub fn track_held(&mut self, now_ms: u32, sample: impl FnOnce() -> [u8; ROWS]) -> bool {
        if self.tracking_held() {
            self.radio.half.scan_radio(now_ms, sample());
        }
        self.tracking_held()
    }

    pub fn tracking_held(&self) -> bool {
        !self.radio.parked && self.radio.half.handover_held != [0; ROWS]
    }

    pub fn advance(&mut self, now_ms: u32, send: impl FnOnce(Frame<'_>) -> bool) -> StartupState {
        self.radio.advance_setup(now_ms, send)
    }

    /// Timer after advance, including a pairing deadline while SPI is blocked.
    pub fn wake_in_ms(&self, now_ms: u32) -> Option<u32> {
        self.radio.startup.wake_in_ms(now_ms)
    }

    pub fn accept(&mut self, now_ms: u32, reply: Frame<'_>) -> Result<(), Error> {
        self.radio.now = now_ms;
        self.radio.startup.expire(now_ms);
        if reply.command == RESTARTED {
            self.radio.startup.accept(now_ms, reply)?;
            self.radio.restart();
            return Ok(());
        }
        // Pipe events can follow the last acknowledgement in the same SPI transfer.
        if battery_frame(reply.command) || self.radio.startup.complete().is_some() {
            return self.radio.receive_at(now_ms, reply);
        }
        self.radio.accept_setup(reply)
    }

    #[cfg(any(test, all(target_os = "none", feature = "mixed-budget")))]
    pub(super) fn finish_or_wired(mut self) -> Option<Radio<'a>> {
        match self.outcome() {
            None if self.radio.startup.radio.is_none() => self.radio.pipe = Pipe::NeedsStartup,
            Some(StartupState::Restarted) => self.radio.reprobe()?,
            Some(StartupState::TimedOut | StartupState::Rejected(_)) => {
                self.radio.pipe = Pipe::NeedsStartup
            }
            Some(StartupState::Ready) => self.radio.device_address = self.radio.startup.identity(),
            _ => return None,
        }
        Some(self.radio)
    }

    pub fn finish(mut self) -> Option<Radio<'a>> {
        self.radio.device_address = self.radio.startup.complete()?.0;
        Some(self.radio)
    }
}

impl Drop for Radio<'_> {
    fn drop(&mut self) {
        if !self.parked {
            self.half.reset();
            self.half.last_poll = None;
        }
    }
}

pub(super) fn check_pipe(side: Side, payload: &[u8]) -> Result<(), Error> {
    let [number] = payload else {
        return Err(Error::InvalidLength);
    };
    let expected = if side == Side::Left { 1 } else { 2 };
    if *number != expected {
        return Err(Error::UnexpectedDevice);
    }
    Ok(())
}

impl<'a> Radio<'a> {
    fn refresh_address(&mut self) {
        if let Some(address) = self.half.address {
            self.startup.select_address(address);
        }
    }

    pub(super) fn advance_setup(
        &mut self,
        now_ms: u32,
        send: impl FnOnce(Frame<'_>) -> bool,
    ) -> StartupState {
        self.now = now_ms;
        self.refresh_address();
        let state = self.startup.advance(now_ms, send);
        if self.pipe == Pipe::Restarted
            && matches!(state, StartupState::TimedOut | StartupState::Rejected(_))
        {
            self.pipe = Pipe::NeedsStartup;
        }
        state
    }

    pub(super) fn recovery_wake(&self, now: u32) -> Option<u32> {
        self.startup.wake_in_ms(now)
    }

    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    pub(super) fn retry_cold_start(&mut self, now: u32) -> Option<u32> {
        const BACKOFF_MS: u32 = 250;
        let silent = self.startup.outcome() == Some(StartupState::TimedOut);
        // Give the final key release time to leave before setup closes the pipe.
        if !self.parked && matches!(self.pipe, Pipe::TimedOut | Pipe::Rejected(_)) {
            let elapsed = now.wrapping_sub(*self.retry_from.get_or_insert(now));
            if elapsed < BACKOFF_MS {
                return Some(BACKOFF_MS - elapsed);
            }
            self.now = now;
            #[cfg(all(
                feature = "dock-budget",
                feature = "mixed-budget",
                any(test, target_os = "none")
            ))]
            {
                let (kind, code) = match self.pipe {
                    Pipe::Rejected(status) => (8, status),
                    _ => (7, self.seen),
                };
                self.note_fault(kind, code);
            }
            self.contain_fault();
        }
        // Ready here means a working pipe was given up after its last release.
        let lost = !self.parked && self.startup.outcome() == Some(StartupState::Ready);
        if self.pipe != Pipe::NeedsStartup || !(silent || lost || self.faulted) || self.retries == 0
        {
            self.retry_from = None;
            return None;
        }
        // Stay in NeedsStartup so a boot notification still gets through.
        let elapsed = now.wrapping_sub(*self.retry_from.get_or_insert(now));
        if elapsed < BACKOFF_MS {
            return Some(BACKOFF_MS - elapsed);
        }
        self.now = now;
        self.reprobe()?;
        self.startup.start_now();
        self.retry_from = None;
        self.retries -= 1;
        self.retried = now;
        self.faulted = false;
        self.read = Read::Idle;
        self.drain = None;
        self.pipe = Pipe::Restarted;
        Some(0)
    }

    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(super) fn recover(&mut self, now: u32) {
        self.now = now;
        if self.parked {
            self.half.restart_link();
        }
        self.contain_fault();
    }

    /// Radio faults must not stop the scanner. A spell of working radio renews the setup retries.
    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    pub(super) fn contain_fault(&mut self) {
        if !self.stopped() && self.now.wrapping_sub(self.retried) >= STABLE_MS {
            self.retries = RETRIES;
        }
        if self.parked {
            self.cancel_traffic(true);
            self.pipe = Pipe::NeedsStartup;
        } else {
            self.detach(Pipe::NeedsStartup);
        }
        self.faulted = true;
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        self.note_fault(9, 0);
        self.half.clear_battery();
    }

    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    fn renew_retries(&mut self) {
        self.retries = RETRIES;
        if matches!(self.pipe, Pipe::TimedOut | Pipe::Rejected(_)) {
            self.pipe = Pipe::NeedsStartup;
            self.faulted = true;
        }
    }

    fn battery_event(&mut self, frame: Frame<'_>) -> Result<(), Error> {
        let result = self.half.battery_event(frame);
        // Late and unlisted readings expire in the monitor. They say nothing about the link.
        #[cfg(any(
            test,
            all(feature = "dock-budget", target_arch = "arm", target_os = "none")
        ))]
        let result = result.or(Ok(()));
        result
    }

    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    #[inline(never)]
    pub(super) fn note_fault(&mut self, kind: u32, code: u16) {
        if self.first_fault == 0 {
            self.first_fault = kind << 16 | u32::from(code);
        }
    }

    /// Retries left, progress and the pipe state, placed for the trace record.
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(super) fn progress(&self) -> u32 {
        let state = match self.pipe {
            Pipe::Down => 0,
            Pipe::Up => 1 | 1 << 4,
            Pipe::AwaitingRelease => 2,
            Pipe::TimedOut => 3,
            Pipe::Rejected(_) => 4,
            Pipe::Releasing => 5,
            Pipe::NeedsStartup => 6,
            Pipe::Restarted => 7,
        };
        let read = matches!(self.pending, Some((_, Pending::Read { .. })));
        let online = u32::from(self.half.online());
        u32::from(self.retries) << 20
            | online << 7
            | u32::from(self.half.phase == Phase::Ack) << 6
            | u32::from(read) << 5
            | online << 3
            | state
    }

    pub(super) fn paired(&self) -> bool {
        self.startup.radio.is_some()
    }

    pub(super) fn quiet(&self, now: u32) -> bool {
        self.startup.quiet(now)
    }

    pub(super) fn receive_at(&mut self, now: u32, frame: Frame<'_>) -> Result<(), Error> {
        self.now = now;
        self.receive(frame)
    }

    /// Keep passing coprocessor events to receive while the cable owns the matrix.
    pub fn cable(&mut self) -> &mut Half {
        if !self.parked {
            if self.pipe == Pipe::AwaitingRelease {
                self.pipe = Pipe::Up;
            }
            self.cancel_traffic(true);
            self.clear_handover();
            if self.pipe == Pipe::Releasing {
                self.pipe = Pipe::NeedsStartup;
            }
            #[cfg(any(
                test,
                all(feature = "dock-budget", target_arch = "arm", target_os = "none")
            ))]
            self.renew_retries();
            self.half.reset();
            #[cfg(any(test, feature = "mixed-budget"))]
            {
                self.half.radio_unavailable = self.pipe == Pipe::NeedsStartup;
            }
            self.half.handover_held = [0; ROWS];
            self.half.last_poll = None;
            self.light_hold = None;
            self.parked = true;
        }
        self.half
    }

    fn leave_cable(&mut self, now: u32) -> Result<(), Error> {
        if !self.parked
            || !matches!(
                self.pipe,
                Pipe::Up | Pipe::Down | Pipe::Restarted | Pipe::NeedsStartup
            )
            || self.half.phase != Phase::Start
            || !matches!(self.half.step, Step::Idle)
        {
            return Err(Error::UnexpectedCommand);
        }
        #[cfg(all(feature = "mixed-budget", feature = "dock-budget"))]
        {
            self.search_started = None;
        }
        #[cfg(any(
            test,
            all(feature = "dock-budget", target_arch = "arm", target_os = "none")
        ))]
        self.renew_retries();
        self.parked = false;
        self.last_scan = None;
        self.half.last_poll = None;
        self.now = now;
        Ok(())
    }

    /// Resume only after the wired link has detached. A changed pairing needs reconfiguration.
    /// The first address supplied over cable starts a fresh radio handshake on detach.
    pub fn resume(&mut self, now: u32) -> Result<(), Error> {
        self.resume_link(now, false)
    }

    #[cfg_attr(feature = "mixed-budget", inline(never))]
    pub(super) fn resume_link(&mut self, now: u32, replace: bool) -> Result<(), Error> {
        if self.pipe == Pipe::Restarted {
            self.refresh_address();
        }
        #[cfg(any(
            test,
            all(feature = "dock-budget", target_arch = "arm", target_os = "none")
        ))]
        if self.pipe == Pipe::NeedsStartup && self.paired() {
            self.faulted |= self.startup.radio.map(|(_, address)| address) != self.half.address;
            self.refresh_address();
        }
        if self.startup.radio != self.half.address.map(|address| (self.half.side, address)) {
            if !replace && self.paired() {
                return Err(Error::UnexpectedDevice);
            }
            self.switch_pairing(now)?;
            self.begin_handover(now, self.half.handover_held);
            return Ok(());
        }
        self.leave_cable(now)?;
        if self.pipe == Pipe::Up {
            self.begin_handover(now, self.half.handover_held);
        }
        Ok(())
    }

    #[cfg(all(
        feature = "dock-budget",
        any(test, target_os = "none"),
        feature = "mixed-budget"
    ))]
    pub(crate) fn leave_dock(&mut self, now: u32, keys: crate::Debounce) -> Result<(), Error> {
        let address = self.half.address.ok_or(Error::UnexpectedDevice)?;
        self.half.reset();
        self.half.clear_battery();
        let held = keys.stable;
        self.half.keys = keys;
        self.half.handover_held = held;
        self.leave_cable(now)?;
        self.pipe = Pipe::Restarted;
        self.pending = None;
        self.read = Read::Idle;
        self.drain = None;
        self.startup =
            Startup::for_radio(now, self.quiet_ms, self.timeout_ms, self.half.side, address);
        self.startup.replace_pairing();
        self.begin_handover(now, held);
        Ok(())
    }

    fn switch_pairing(&mut self, now: u32) -> Result<(), Error> {
        let address = self.half.address.ok_or(Error::UnexpectedDevice)?;
        let replace = self.paired();
        if let Some((side, previous)) = self.startup.radio {
            if self.half.side != side || address == previous {
                return Err(Error::UnexpectedDevice);
            }
            if self.pipe == Pipe::NeedsStartup {
                return Err(Error::UnexpectedCommand);
            }
        }
        self.leave_cable(now)?;
        self.pipe = Pipe::Restarted;
        self.read = Read::Idle;
        self.pending = None;
        self.drain = None;
        self.startup = Startup::for_radio(
            now,
            if replace { 0 } else { self.quiet_ms },
            self.timeout_ms,
            self.half.side,
            address,
        );
        if replace {
            self.startup.replace_pairing();
        }
        Ok(())
    }

    /// After cable pairing, stop the old role before opening the new one on the same SPI link.
    pub fn reconfigure(mut self, now: u32) -> Result<RadioStartup<'a>, Error> {
        self.switch_pairing(now)?;
        self.pipe = Pipe::Down;
        Ok(RadioStartup { radio: self })
    }

    pub fn pipe(&self) -> Pipe {
        self.pipe
    }

    pub fn lights(&self) -> &Lights {
        self.half.lights()
    }

    fn stopped(&self) -> bool {
        matches!(self.pipe, Pipe::Restarted | Pipe::NeedsStartup)
    }

    fn next_drain(&self) -> Option<Drain> {
        self.drain
            .filter(|&drain| drain == Drain::Release || self.pipe == Pipe::Up)
    }

    fn key_settling(&self) -> bool {
        self.half.online() && self.half.keys.sample != self.half.keys.stable
    }

    fn read_due(&self) -> bool {
        if self.pipe != Pipe::Up {
            return false;
        }
        match self.read {
            Read::Idle => return false,
            Read::Retry => return true,
            Read::Deferred(since) => {
                if self.key_settling()
                    && self.now.wrapping_sub(since) < u32::from(crate::RF_SETTLE_MS)
                {
                    return false;
                }
            }
            Read::Ready | Read::Unconfirmed => (),
        }
        !self.connect
            && (self.handover.is_some()
                || (self.keys.is_empty() && self.release_in_ms(self.now) != Some(0)))
    }

    fn begin_handover(&mut self, now: u32, held: [u8; ROWS]) {
        let first = self.keys.front().copied();
        let report = first.map_or_else(
            || rf::KeyReport::new(held, self.alternate),
            |keys| keys.subset(held),
        );
        self.handover = Some(RejoinWindow {
            since: now,
            report: rf::Handover {
                held: report,
                queued: report.rows != [0; ROWS] && first == Some(report),
            },
        });
    }

    fn clear_handover(&mut self) {
        self.handover = None;
        self.keys.clear();
    }

    fn cancel_traffic(&mut self, keep_sync: bool) {
        self.refresh = None;
        if self.drain == Some(Drain::Release) {
            self.drain = Some(Drain::Status);
        }
        self.len = 0;
        self.connect = false;
        self.rejoin = Rejoin::Idle;
        // The coprocessor clears the bytes on a pipe change but retains the notification.
        if keep_sync && self.read == Read::Retry {
            self.read = Read::Ready;
        }
        if matches!(self.pending, Some((_, Pending::Read { .. }))) && self.read == Read::Idle {
            self.read = Read::Unconfirmed;
        }
        if !(keep_sync && matches!(self.pending, Some((_, Pending::Drain))))
            && self.pending.take().is_some()
        {
            self.drain.get_or_insert(Drain::Status);
        }
    }

    fn detach(&mut self, state: Pipe) {
        let held = self.half.sent.is_some_and(|rows| rows != [0; ROWS])
            || matches!(self.pending, Some((_, Pending::Write(Outgoing::Keys(rows)))) if rows != [0; ROWS]);
        let release = self.pipe == Pipe::Up
            && matches!(state, Pipe::TimedOut | Pipe::Rejected(_) | Pipe::Releasing)
            && held;
        self.pipe = state;
        self.cancel_traffic(state == Pipe::Down);
        if state != Pipe::Restarted || self.handover.is_none() {
            self.clear_handover();
        }
        if release {
            let _ = self.keys.push_back(rf::KeyReport::default());
        } else if state == Pipe::Releasing {
            self.pipe = Pipe::NeedsStartup;
        }
        if !self.parked {
            if state != Pipe::Restarted {
                self.light_hold = None;
            } else if self.half.online() && !self.half.lights.asleep {
                self.light_hold.get_or_insert(self.now);
            }
            self.half.reset();
        }
    }

    fn timeout_in_ms(&self, now: u32) -> Option<u32> {
        let (sent, pending) = self.pending?;
        let limit = if self.drain == Some(Drain::VersionBusy) {
            self.timeout_ms.min(24)
        } else if matches!(self.drain, Some(Drain::Version | Drain::FinalStatus)) {
            self.timeout_ms.min(8)
        } else if matches!(pending, Pending::Ungranted) {
            self.timeout_ms.min(KEY_RECOVERY_MS)
        } else if matches!(pending, Pending::Drain)
            && self.pipe == Pipe::Up
            && self.half.sent.is_some_and(|rows| rows != [0; ROWS])
            && self
                .keys
                .front()
                .is_some_and(|report| report.rows == [0; ROWS])
        {
            self.timeout_ms.min(dygma_protocol::FAST_DISCONNECT_MS)
        } else {
            self.timeout_ms
        };
        Some(limit.saturating_sub(now.wrapping_sub(sent)))
    }

    pub(super) fn watch_columns(&self) -> bool {
        self.half.keys.sample == [0; ROWS] && self.half.keys.stable == [0; ROWS]
    }

    fn release_and_sync(&mut self) {
        self.refresh = None;
        self.keys.clear();
        self.pending = None;
        self.half.sent = None;
        self.drain = Some(Drain::Release);
        if !self.watch_columns() {
            self.pipe = Pipe::AwaitingRelease;
        }
    }

    fn release_reply_in_ms(&self, now: u32) -> Option<u32> {
        let (sent, Pending::Write(Outgoing::Keys(rows))) = self.pending? else {
            return None;
        };
        let previous = self.half.sent?;
        rows.iter()
            .zip(previous)
            .all(|(after, before)| after & !before == 0)
            .then(|| KEY_RECOVERY_MS.saturating_sub(now.wrapping_sub(sent)))
    }

    pub(super) fn lost_grant(&mut self, since: u32) {
        if matches!(self.pending, Some((sent, Pending::Write(Outgoing::Keys(_)))) if sent == since)
        {
            self.pending = Some((since, Pending::Ungranted));
        }
    }

    /// The bus finished the write. Only bypass a missing press reply for a final release.
    pub(super) fn spi_idle(&mut self) {
        if let Some((_, Pending::Write(Outgoing::Keys(rows)))) = self.pending
            && rows != [0; ROWS]
            && self.watch_columns()
            && self
                .keys
                .iter()
                .enumerate()
                .all(|(i, keys)| keys.rows == [0; ROWS] || (i == 0 && keys.rows == rows))
        {
            self.release_and_sync();
        }
    }

    #[cfg(all(feature = "mixed-budget", feature = "dock-budget"))]
    fn search_feedback(&mut self, now: u32) {
        let red = if self.half.online() {
            self.search_started = None;
            0
        } else {
            let elapsed = now.wrapping_sub(*self.search_started.get_or_insert(now));
            if (500..6500).contains(&elapsed)
                && !self.holding_lights()
                && !matches!(
                    self.half.lights.battery,
                    Some(crate::Battery::Level(0..=20))
                )
            {
                let step = ((elapsed - 500) / 100 % 20) as u8;
                4 * (10 - step.abs_diff(10))
            } else {
                0
            }
        };
        self.half.repaint |= self.half.lights.searching != red;
        self.half.lights.searching = red;
    }

    /// Call before processing incoming frames. Only sample on a matrix wake or scan deadline.
    pub fn advance(&mut self, now: u32, column_wake: bool, sample: impl FnOnce() -> [u8; ROWS]) {
        if self.parked {
            return;
        }
        self.now = now;
        if self.light_hold_ms(now) == Some(0) {
            self.light_hold = None;
        }
        if !self.stopped() {
            self.half.age_battery(now);
        }
        if self
            .handover
            .as_ref()
            .is_some_and(|h| now.wrapping_sub(h.since) >= dygma_protocol::FAST_DISCONNECT_MS)
        {
            self.clear_handover();
        }
        if self.timeout_in_ms(now) == Some(0) {
            match (self.pending, self.drain) {
                (Some((_, Pending::Ungranted)), _) => {
                    self.pending = None;
                    self.drain = Some(Drain::Status);
                }
                (Some((_, Pending::Drain)), Some(Drain::Status)) => {
                    self.pending = None;
                    self.drain = Some(Drain::Address);
                }
                (
                    Some((_, Pending::Drain)),
                    Some(stage @ (Drain::Address | Drain::VersionBusy)),
                ) if self.pipe == Pipe::Up && self.read == Read::Retry && self.half.online() => {
                    self.pending = None;
                    self.drain = Some(if stage == Drain::Address {
                        Drain::Version
                    } else {
                        Drain::FinalStatus
                    });
                }
                (Some((_, Pending::Drain)), _) => self.detach(Pipe::Releasing),
                (Some((_, Pending::Write(Outgoing::Keys(rows)))), None)
                    if self.pipe == Pipe::Up
                        && self.half.online()
                        && (rows != [0; ROWS] || self.half.sent.is_some()) =>
                {
                    self.release_and_sync();
                }
                _ => self.detach(Pipe::TimedOut),
            }
        }
        #[cfg(all(feature = "mixed-budget", feature = "dock-budget"))]
        self.search_feedback(now);
        let due = if self.watch_columns() {
            column_wake || self.last_scan.is_none()
        } else {
            self.last_scan != Some(now)
        };
        if due {
            self.scan(now, sample());
            self.last_scan = Some(now);
        }
        self.half.repaint |= self
            .half
            .lights
            .tick(now, self.half.side, self.half.keys.stable);
    }

    /// After draining work, wait for an interrupt or the earliest remaining deadline.
    pub fn wake(&self, now: u32, can_send: bool) -> Wake {
        if self.parked {
            return Wake {
                watch_columns: false,
                in_ms: None,
            };
        }
        let watch_columns = self.watch_columns();
        let scan = match self.last_scan {
            None => Some(0),
            Some(_) if watch_columns => None,
            Some(last) => Some(u32::from(now == last)),
        };
        let light = self
            .light_hold_ms(now)
            .or_else(|| self.half.lights.wake_in_ms(now));
        let transport = if self.pipe == Pipe::Restarted {
            self.recovery_wake(now).or_else(|| can_send.then_some(0))
        } else if !can_send || self.stopped() {
            None
        } else if self.pending.is_some() {
            self.release_reply_in_ms(now)
        } else if self.next_drain().is_some() || self.read_due() || self.outgoing().is_some() {
            Some(0)
        } else {
            let battery = self.half.battery_wake_in_ms(now);
            [
                self.release_in_ms(now),
                self.rejoin_in_ms(now),
                Some(battery),
            ]
            .into_iter()
            .flatten()
            .min()
        };
        Wake {
            watch_columns,
            in_ms: [scan, light, transport, self.timeout_in_ms(now)]
                .into_iter()
                .flatten()
                .min(),
        }
    }

    fn scan(&mut self, now: u32, rows: [u8; ROWS]) {
        let previous = self.half.keys.stable;
        self.half.scan_radio(now, rows);
        if self.pipe == Pipe::AwaitingRelease {
            if self.watch_columns() {
                self.pipe = Pipe::Up;
            }
            return;
        }
        if self.half.keys.stable == previous {
            return;
        }
        for ((bits, before), after) in self
            .alternate
            .iter_mut()
            .zip(previous)
            .zip(self.half.keys.stable)
        {
            *bits ^= after & !before;
        }
        if matches!(self.rejoin, Rejoin::OnInput) {
            self.rejoin = Rejoin::Probe;
            self.begin_handover(now, self.half.handover_held);
        }
        if self.half.online() || self.handover.is_some() {
            self.refresh = None;
            if self.keys.is_full() {
                self.keys.pop_back();
            }
            let last = self.keys.back().map(|r| r.rows).or(self.half.sent);
            if last != Some(self.half.keys.stable) {
                let _ = self
                    .keys
                    .push_back(rf::KeyReport::new(self.half.keys.stable, self.alternate));
            }
        }
    }

    fn light_hold_ms(&self, now: u32) -> Option<u32> {
        self.light_hold
            .map(|start| LIGHT_HOLD_MS.saturating_sub(now.wrapping_sub(start)))
    }

    pub(super) fn holding_lights(&self) -> bool {
        self.light_hold.is_some()
    }

    pub fn repaint(&mut self) -> Option<&Lights> {
        if self.holding_lights() {
            return None;
        }
        core::mem::take(&mut self.half.repaint).then_some(&self.half.lights)
    }

    pub fn battery_request(&mut self, now_ms: u32) -> Option<Frame<'static>> {
        if self.parked {
            return self.half.battery_request(now_ms);
        }
        if self.stopped()
            || self.pipe == Pipe::Releasing
            || self.pending.is_some()
            || self.next_drain().is_some()
        {
            return None;
        }
        self.half.battery_request(now_ms)
    }

    fn pipe_event(&mut self, frame: Frame<'_>) -> Result<(), Error> {
        check_pipe(self.half.side, frame.payload)?;
        match frame.command {
            PIPE_UP if self.pipe == Pipe::Down => self.pipe = Pipe::Up,
            PIPE_UP if matches!(self.pipe, Pipe::Up | Pipe::AwaitingRelease) => (),
            PIPE_DOWN if self.pipe == Pipe::Releasing => self.detach(Pipe::NeedsStartup),
            PIPE_DOWN => self.detach(Pipe::Down),
            DATA_READY if self.pipe != Pipe::Down => {
                self.note_backlog();
                if matches!(self.read, Read::Idle | Read::Unconfirmed) {
                    self.read = Read::Ready;
                }
            }
            _ => return Err(Error::UnexpectedCommand),
        }
        Ok(())
    }

    fn note_backlog(&mut self) {
        if self.drain == Some(Drain::Version) && matches!(self.pending, Some((_, Pending::Drain))) {
            self.drain = Some(Drain::VersionBusy);
        }
    }

    fn acknowledge(&mut self, payload: &[u8]) -> Result<(), Error> {
        let status = u16::from_le_bytes(payload.try_into().map_err(|_| Error::InvalidLength)?);
        if self.drain.is_some() {
            if status == 1 {
                self.note_backlog();
            }
            return Ok(());
        }
        if let Some((_, Pending::Read { retry })) = self.pending
            && status == 0x108
        {
            if retry {
                self.detach(Pipe::Rejected(status));
            } else {
                self.pending = None;
                self.len = 0;
                self.read = Read::Retry;
                self.drain = Some(Drain::Status);
            }
            return Ok(());
        }
        let Some((_, Pending::Write(out))) = self.pending else {
            return Err(Error::UnexpectedCommand);
        };
        match status {
            0 => {
                self.pending = None;
                if matches!(out, Outgoing::Probe) {
                    self.rejoin = match self.rejoin {
                        Rejoin::Probe => Rejoin::Waiting(self.now),
                        _ => Rejoin::OnInput,
                    };
                    return Ok(());
                }
                self.finish_write(out, self.now);
            }
            2 => (),
            code => self.detach(Pipe::Rejected(code)),
        }
        Ok(())
    }

    fn finish_write(&mut self, out: Outgoing, at: u32) {
        if let Outgoing::Keys(rows) = out {
            if self.keys.front().is_some_and(|r| r.rows == rows) {
                self.keys.pop_front();
            }
            // A local acknowledgement cannot confirm delivery to the Neuron.
            let released = self.half.sent.is_some_and(|old| {
                old.iter()
                    .zip(rows)
                    .any(|(before, after)| before & !after != 0)
            });
            self.refresh = if !self.keys.is_empty() {
                None
            } else if released {
                Some(Refresh::First(at))
            } else if self.session.is_some() && matches!(self.refresh, Some(Refresh::First(_))) {
                Some(Refresh::Final(at))
            } else {
                None
            };
        }
        self.connect = false;
        self.half.confirm(out);
    }

    fn reprobe(&mut self) -> Option<()> {
        let (side, address) = self.startup.radio?;
        self.startup = Startup::for_radio(self.now, self.quiet_ms, self.timeout_ms, side, address);
        Some(())
    }

    fn restart(&mut self) {
        if !self.parked {
            let mut held = self.half.handover_held;
            let stable = self.half.keys.stable;
            let sent = self.half.sent.unwrap_or_default();
            let pending = match self.pending {
                Some((_, Pending::Write(Outgoing::Keys(rows)))) => rows,
                _ => [0; ROWS],
            };
            for i in 0..ROWS {
                held[i] |= sent[i] | pending[i];
                self.half.handover_held[i] = held[i] & stable[i];
            }
            if self.handover.is_none() && (self.half.online() || self.watch_columns()) {
                // A local acknowledgement does not prove the Neuron saw the press.
                if self.keys.is_empty() && stable != [0; ROWS] {
                    let _ = self
                        .keys
                        .push_back(rf::KeyReport::new(stable, self.alternate));
                }
                if self.keys.is_empty() {
                    held = [0; ROWS];
                }
                self.begin_handover(self.now, held);
            }
        }
        self.half.clear_battery();
        self.detach(Pipe::Restarted);
        self.read = Read::Idle;
        self.drain = None;
    }

    fn sync_reply(&mut self, frame: Frame<'_>, drain: Drain) -> Result<(), Error> {
        let pending = matches!(self.pending, Some((_, Pending::Drain)));
        let current = match frame.command {
            0x801f | 0x8211 => {
                frame.received(self.half.side)?;
                self.note_backlog();
                if self.read == Read::Unconfirmed {
                    self.read = Read::Idle;
                }
                return Ok(());
            }
            0x8001 => {
                if frame.payload != [1] {
                    return Err(Error::InvalidLength);
                }
                drain == Drain::Status || (drain == Drain::FinalStatus && pending)
            }
            0x8004 if !matches!(drain, Drain::Status | Drain::Release) => {
                if frame.payload.len() != self.device_address.len() {
                    return Err(Error::InvalidLength);
                }
                if frame.payload != self.device_address {
                    self.detach(Pipe::NeedsStartup);
                    return Err(Error::UnexpectedDevice);
                }
                drain == Drain::Address
            }
            0x8005
                if matches!(
                    drain,
                    Drain::Version | Drain::VersionBusy | Drain::FinalStatus
                ) =>
            {
                if frame.payload.len() != 8 {
                    return Err(Error::InvalidLength);
                }
                if !self
                    .startup
                    .complete()
                    .is_some_and(|(_, version)| frame.payload == version)
                {
                    self.detach(Pipe::NeedsStartup);
                    return Err(Error::UnexpectedDevice);
                }
                drain != Drain::FinalStatus
            }
            _ => return Err(Error::UnexpectedCommand),
        };
        if !current {
            self.note_backlog();
            return Ok(());
        }
        if self.pipe == Pipe::Releasing {
            return Ok(());
        }
        if !pending {
            return Err(Error::UnexpectedCommand);
        }
        self.pending = None;
        self.drain = None;
        Ok(())
    }

    fn accepts_identity(&self, id: &[u8]) -> bool {
        id != [0; 6]
            && id != [255; 6]
            && (self.device_address == [0; 6] || id == self.device_address)
    }

    fn accept_setup(&mut self, reply: Frame<'_>) -> Result<(), Error> {
        if self.startup.stopping() && matches!(reply.command, DATA_READY | PIPE_UP | PIPE_DOWN) {
            return check_pipe(self.half.side, reply.payload);
        }
        if reply.command == 0x8004
            && reply.payload.len() == 6
            && !self.accepts_identity(reply.payload)
        {
            return Err(Error::UnexpectedDevice);
        }
        if self.startup.draining() {
            match reply.command {
                0x8002 if reply.payload.len() == 2 => return Ok(()),
                0x801f | 0x8211 => return reply.received(self.half.side).map(|_| ()),
                0x8004 if reply.payload.len() == 6 && reply.payload != self.device_address => {
                    return Err(Error::UnexpectedDevice);
                }
                _ => (),
            }
        }
        let learn = reply.command == 0x8004 && self.device_address == [0; 6];
        let payload = reply.payload;
        self.startup.accept(self.now, reply)?;
        if learn {
            self.device_address.copy_from_slice(payload);
        }
        Ok(())
    }

    pub fn receive(&mut self, frame: Frame<'_>) -> Result<(), Error> {
        if frame.command == RESTARTED {
            if !frame.payload.is_empty() {
                return Err(Error::InvalidLength);
            }
            self.reprobe().ok_or(Error::UnexpectedDevice)?;
            self.restart();
            return Ok(());
        }
        if self.pipe == Pipe::Restarted {
            if frame.command == 0x8004
                && frame.payload.len() == 6
                && !self.accepts_identity(frame.payload)
            {
                self.pipe = Pipe::NeedsStartup;
                if self.parked {
                    return Ok(());
                }
                return Err(Error::UnexpectedDevice);
            }
            // A probe sent just before a reboot can be answered just after it.
            #[cfg(any(
                test,
                all(feature = "dock-budget", target_arch = "arm", target_os = "none")
            ))]
            if self.startup.stale(frame.command) {
                return Ok(());
            }
            if battery_frame(frame.command) {
                return self.battery_event(frame);
            }
            self.accept_setup(frame)?;
            match self.startup.outcome() {
                Some(StartupState::Ready) => {
                    self.pipe = Pipe::Down;
                    if !self.parked {
                        self.rejoin = Rejoin::Probe;
                    }
                }
                Some(StartupState::TimedOut | StartupState::Rejected(_)) => {
                    self.pipe = Pipe::NeedsStartup
                }
                _ => (),
            }
            return Ok(());
        }
        if frame.command == 0x8002 {
            return self.acknowledge(frame.payload);
        }
        if battery_frame(frame.command) && (self.parked || !self.stopped()) {
            return self.battery_event(frame);
        }
        #[cfg(any(
            test,
            all(feature = "dock-budget", target_arch = "arm", target_os = "none")
        ))]
        if battery_frame(frame.command) {
            return Ok(());
        }
        if self.pipe == Pipe::NeedsStartup && frame.command == DATA_READY {
            return check_pipe(self.half.side, frame.payload);
        }
        if self.stopped() {
            return Err(Error::UnexpectedCommand);
        }
        if matches!(frame.command, DATA_READY | PIPE_UP | PIPE_DOWN) {
            return self.pipe_event(frame);
        }
        if let Some(drain) = self.drain {
            return self.sync_reply(frame, drain);
        }
        let bytes = frame.received(self.half.side)?;
        if !matches!(self.pending, Some((_, Pending::Read { .. }))) {
            return Err(Error::UnexpectedCommand);
        }
        self.pending = None;
        let mut error = None;
        for &byte in bytes {
            self.input[self.len] = byte;
            self.len += 1;
            loop {
                let consumed = match Packet::from_rf(&self.input[..self.len]) {
                    Ok((mut packet, rest)) => {
                        let consumed = self.len - rest.len();
                        if packet.device != rf::NEURON {
                            error.get_or_insert(Error::UnexpectedDevice);
                        } else if packet.command == rf::RF_ADDRESS {
                            error.get_or_insert(Error::UnexpectedCommand);
                        } else if packet.command == 3 && packet.payload.is_empty() {
                            self.light_hold = None;
                            self.refresh = None;
                            self.clear_handover();
                            self.connect = false;
                            self.rejoin = Rejoin::Idle;
                            self.half.reset();
                        } else {
                            let ack = packet.command == 2 && self.half.phase == Phase::Ack;
                            let mut seen = false;
                            if ack {
                                self.session = None;
                                if let Some((session, accepted)) =
                                    rf::Session::confirmation(packet.payload)
                                {
                                    self.session = Some(session);
                                    seen = accepted;
                                    packet.payload = &[];
                                }
                            }
                            match self.half.command(packet) {
                                Ok(Step::Request(Outgoing::Connect)) => {
                                    self.refresh = None;
                                    if self.half.phase != Phase::Ack {
                                        self.half.reset();
                                    }
                                    if self.handover.is_none() {
                                        self.keys.clear();
                                    }
                                    self.connect = true;
                                    self.rejoin = Rejoin::Idle;
                                }
                                Ok(_) if self.half.online() => {
                                    if matches!(
                                        (packet.command, packet.payload),
                                        (4, _) | (21, _) | (20, [0, 0, _, _])
                                    ) {
                                        self.light_hold = None;
                                    }
                                    if let Some(window) = self.handover.take()
                                        && seen
                                        && window.report.queued
                                        && self.keys.front() == Some(&window.report.held)
                                    {
                                        self.half.sent = self.keys.pop_front().map(|r| r.rows);
                                    }
                                    self.connect = false;
                                }
                                Ok(_) => (),
                                Err(Error::UnexpectedCommand) if self.stale_update(packet) => (),
                                Err(e) => {
                                    error.get_or_insert(e);
                                }
                            }
                        }
                        consumed
                    }
                    Err(Error::Truncated) => break,
                    Err(Error::InvalidCrc) => {
                        error.get_or_insert(Error::InvalidCrc);
                        self.len
                    }
                    Err(e) => {
                        error.get_or_insert(e);
                        1
                    }
                };
                self.input.copy_within(consumed..self.len, 0);
                self.len -= consumed;
            }
        }
        error.map_or(Ok(()), Err)
    }

    fn stale_update(&self, packet: Packet<'_>) -> bool {
        // A Neuron that missed the outage can still be sending its previous display state.
        (self.handover.is_some() || !matches!(self.rejoin, Rejoin::Idle))
            && matches!(packet.command, 4 | 20 | 21 | 23..=25 | 40..=42 | 51 | 52)
    }

    fn release_in_ms(&self, now: u32) -> Option<u32> {
        let (sent, delay) = match self.refresh? {
            Refresh::First(sent) => (sent, KEY_RECOVERY_MS),
            // Let a fragmented downlink finish without waiting forever for its tail.
            Refresh::Final(sent) if self.len != 0 => (sent, 6 * KEY_RECOVERY_MS),
            Refresh::Final(sent) => (sent, 2 * KEY_RECOVERY_MS),
        };
        Some(delay.saturating_sub(now.wrapping_sub(sent)))
    }

    fn rejoin_in_ms(&self, now: u32) -> Option<u32> {
        match self.rejoin {
            _ if self.pipe != Pipe::Up => None,
            Rejoin::Idle | Rejoin::OnInput => None,
            Rejoin::Probe => Some(0),
            Rejoin::Waiting(sent) => {
                Some(dygma_protocol::FAST_DISCONNECT_MS.saturating_sub(now.wrapping_sub(sent)))
            }
        }
    }

    fn outgoing(&self) -> Option<Outgoing> {
        if self.pipe == Pipe::AwaitingRelease {
            None
        } else if self.connect {
            Some(Outgoing::Connect)
        } else if self.rejoin_in_ms(self.now) == Some(0) {
            Some(Outgoing::Probe)
        } else if self.handover.is_some() {
            None
        } else if let Some(rows) = self.keys.front() {
            Some(Outgoing::Keys(rows.rows))
        } else if self.release_in_ms(self.now) == Some(0) {
            Some(Outgoing::Keys(self.half.keys.stable))
        } else {
            self.half.report()
        }
    }

    /// Return false from send when the transport cannot accept the frame.
    pub fn transmit(&mut self, send: impl FnOnce(Frame<'_>) -> bool) -> Result<bool, Error> {
        if self.parked || self.stopped() {
            return Ok(false);
        }
        let drain = if self.pending.is_some() {
            if self.release_reply_in_ms(self.now) != Some(0) {
                return Ok(false);
            }
            Some(Drain::Status)
        } else {
            self.next_drain()
        };
        if let Some(drain) = drain {
            let command = match drain {
                Drain::Release => {
                    let side = self.half.side;
                    let packet = Outgoing::Keys([0; ROWS]).packet(rf::side_device(side));
                    if !send(Frame::radio(side, packet, &mut [0; MAX_RF_SIZE])?) {
                        return Ok(false);
                    }
                    self.drain = Some(Drain::Status);
                    return Ok(true);
                }
                Drain::Status | Drain::FinalStatus => APP_STATUS,
                Drain::Address => DEVICE_ADDRESS,
                Drain::Version | Drain::VersionBusy => 5,
            };
            if !send(Frame {
                command,
                payload: &[],
            }) {
                return Ok(false);
            }
            if let Some((sent, Pending::Write(out @ Outgoing::Keys(rows)))) = self.pending {
                if self.session.is_some() && self.keys.len() <= 1 && self.half.keys.stable == rows {
                    self.finish_write(out, sent);
                } else {
                    self.refresh = None;
                    if self.half.sent != Some(rows) {
                        self.half.sent = None;
                    }
                }
            }
            self.drain = Some(drain);
            self.pending = Some((self.now, Pending::Drain));
            return Ok(true);
        }
        if self.read == Read::Ready && self.key_settling() {
            self.read = Read::Deferred(self.now);
        }
        if self.read_due() {
            if !send(Frame::read_pipe(self.half.side)) {
                return Ok(false);
            }
            let retry = self.read == Read::Retry;
            self.read = Read::Idle;
            self.pending = Some((self.now, Pending::Read { retry }));
            return Ok(true);
        }
        let Some(out) = self.outgoing() else {
            return Ok(false);
        };
        let mut bytes = [0; MAX_RF_SIZE];
        let side = self.half.side;
        let mut packet = out.packet(rf::side_device(side));
        let mut handover = [0; 4 + ROWS * 2];
        let mut keys = [0; ROWS * 2];
        let idle;
        match out {
            Outgoing::Status([status]) if self.half.keys.stable == [0; ROWS] => {
                if let Some(encoded) = self.session.and_then(|s| s.idle_status(status)) {
                    idle = encoded;
                    packet.command = rf::IDLE_STATUS;
                    packet.payload = &idle;
                }
            }
            Outgoing::Connect => {
                let report = self.handover.as_ref().map_or(
                    rf::Handover {
                        held: rf::KeyReport::new(self.half.handover_held, self.alternate),
                        queued: false,
                    },
                    |window| window.report,
                );
                packet.payload = report.encode(&mut handover);
            }
            Outgoing::Keys(rows) if self.session.is_some() => {
                let report = self
                    .keys
                    .front()
                    .copied()
                    .unwrap_or_else(|| rf::KeyReport::new(rows, self.alternate));
                packet.payload = report.encode(&mut keys);
            }
            _ => (),
        }
        if !send(Frame::radio(side, packet, &mut bytes)?) {
            return Ok(false);
        }
        if self.drain.is_some() {
            // The emergency release and the abandoned write share the same acknowledgement.
            debug_assert!(matches!(out, Outgoing::Keys(rows) if rows == [0; ROWS]));
            self.keys.pop_front();
            if self.pipe == Pipe::Releasing {
                self.pipe = Pipe::NeedsStartup;
            }
        } else {
            self.pending = Some((self.now, Pending::Write(out)));
        }
        Ok(true)
    }
}

#[cfg(all(test, feature = "mixed-budget", feature = "dock-budget"))]
#[test]
fn searching_pulses_only_the_edge_without_scheduling_scans() {
    for side in [Side::Left, Side::Right] {
        let mut half = Half::with_stored_address(side, [1, 2, 3, 4]);
        let start = u32::MAX - 750;
        let mut radio = half.start_radio(start, 8, 200).unwrap().radio;
        for (ms, red) in [
            (0, 0),
            (499, 0),
            (1000, 20),
            (1500, 40),
            (2000, 20),
            (2500, 0),
            (5500, 40),
            (6500, 0),
            (7500, 0),
        ] {
            let now = start.wrapping_add(ms);
            radio.advance(now, false, || [0; ROWS]);
            let wake = radio.wake(now, false);
            assert!(radio.lights().wake_in_ms(now).is_none());
            assert!(wake.watch_columns);
            assert_eq!(radio.lights().key_buffer(), [0; 198]);
            assert_eq!(radio.lights().rgbw(35), [red, 0, 0, 0]);
            assert_eq!(radio.lights().rgbw(87), [red, 0, 0, 0]);
        }
        radio.half.phase = crate::Phase::Online;
        radio.advance(8000, false, || [0; ROWS]);
        radio.detach(Pipe::Down);
        radio.search_feedback(8100);
        radio.search_feedback(9600);
        assert_eq!(radio.lights().rgbw(35), [40, 0, 0, 0]);
        radio.half.set_battery(Some(crate::Battery::Level(20)));
        radio.search_feedback(9700);
        assert_eq!(radio.lights().rgbw(35), [0; 4]);
        radio.half.set_battery(Some(crate::Battery::Level(80)));
        radio.search_feedback(9800);
        assert_ne!(radio.lights().rgbw(35), [0; 4]);
        assert_eq!(radio.cable().lights().rgbw(35), [0; 4]);
    }
}
