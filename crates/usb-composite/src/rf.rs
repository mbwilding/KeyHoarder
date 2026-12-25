//! Host replay of two RF links, from gateway queues to keyboard callbacks.
use core::cell::{Cell, RefCell};
use dygma_connection::samples;
use dygma_connection::{
    hands::Hands,
    link::{Backend, CONNECTED, DISCONNECTED, Handshake, IS_ALIVE, Link, Signals, State},
};
use dygma_protocol::{
    BATTERY_SAVING, Error, HAS_KEYS, MAX_RF_SIZE, OwnedPacket, Packet, ROWS, Side,
    rf::{self, Incoming, PacketQueue, QUEUE_CAPACITY, Receive, Transmit},
};
use dygma_split_link::radio_delivery::RadioLighting;
use dygma_split_link::{
    battery::Battery,
    wired::{BATTERY_LEVEL, BATTERY_STATUS, KEYSCAN_INTERVAL},
};
use heapless::Deque;
use keyboard_engine::lighting::{
    BRIGHTNESS, DEFAULT_LEVELS, Lighting, RETRY_LAYERS, SLEEP, Update,
};
use keyboard_settings::SideEvent;

#[cfg(all(feature = "compact-rf", feature = "spi-diagnostics"))]
pub mod diagnostics {
    use core::sync::atomic::{AtomicU16, Ordering::Relaxed};
    use dygma_protocol::Side;

    static COUNTS: [[AtomicU16; 4]; 2] = [const { [const { AtomicU16::new(0) }; 4] }; 2];

    pub enum Event {
        Connected,
        Disconnected,
        ReadError,
        SendError,
    }

    pub fn record(side: Side, event: Event) {
        let counter = &COUNTS[usize::from(side == Side::Right)][event as usize];
        counter.store(counter.load(Relaxed).wrapping_add(1), Relaxed);
    }

    pub(crate) fn append(out: &mut [u8], len: usize) -> usize {
        for (dst, count) in out[len..]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(COUNTS.as_flattened())
        {
            dst.copy_from_slice(&count.load(Relaxed).to_le_bytes());
        }
        len + 16
    }
}

#[derive(Default)]
pub(crate) struct SideEvents {
    mode: Cell<u8>,
    levels: Cell<Option<[[u8; 2]; 2]>>,
    edits: RefCell<Deque<SideEvent, QUEUE_CAPACITY>>,
}

impl SideEvents {
    pub(crate) fn load(&self, config: &keyboard_settings::Configuration) {
        self.mode.set(config.saving_mode());
        self.levels.set(Some(config.brightness()));
    }

    pub(crate) fn record(&self, event: &SideEvent, inputs: &mut dygma_connection::inputs::Inputs) {
        match *event {
            SideEvent::BatteryStatus(side) => {
                inputs.request(side);
                return;
            }
            SideEvent::Keyscan(_) => (),
            SideEvent::BatterySaving(mode) => self.mode.set(mode),
            SideEvent::Brightness(levels) => self.levels.set(Some(levels)),
        }
        let _ = self.edits.borrow_mut().push_back(*event);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Release {
    #[default]
    Stock,
    OnDetach,
    LatchedLoss,
}

pub const PIPE_CAPACITY: usize = if cfg!(feature = "compact-rf") {
    32
} else {
    QUEUE_CAPACITY
};

struct LevelRetry {
    since_ms: u32,
    stage: LevelStage,
}

enum LevelStage {
    Startup,
    Handover,
    Last,
}

pub struct Pipe {
    side: Side,
    online: bool,
    lost: bool,
    parked: bool,
    released: [u8; ROWS],
    last_keys: Option<rf::KeyReport>,
    tagged: bool,
    level_start: Option<LevelStage>,
    level_retry: Option<LevelRetry>,
    session: rf::Session,
    fresh: bool,
    link: Link,
    rx: Deque<OwnedPacket, PIPE_CAPACITY>,
    tx: PacketQueue<PIPE_CAPACITY>,
    pending: [u8; MAX_RF_SIZE],
    buffered: usize,
}

#[derive(Default)]
struct Dispatch {
    command: Option<u8>,
    more: bool,
    repeated: [u8; ROWS],
}

impl Pipe {
    fn new(side: Side) -> Self {
        let mut link = Link::default();
        link.enable(Backend::Rf);
        Self {
            side,
            online: false,
            lost: false,
            parked: false,
            released: [0; ROWS],
            last_keys: None,
            tagged: false,
            level_start: Some(LevelStage::Startup),
            level_retry: None,
            session: rf::Session::default(),
            fresh: false,
            link,
            rx: Deque::new(),
            tx: PacketQueue::default(),
            pending: [0; MAX_RF_SIZE],
            buffered: 0,
        }
    }

    fn clear_rx(&mut self) {
        self.rx.clear();
        self.buffered = 0;
    }

    pub fn set_online(&mut self, online: bool) {
        self.lost |= self.online && !online;
        self.fresh |= online && !self.online;
        self.online = online;
        self.tx.set_connected(online);
        if !online {
            self.level_retry = None;
            self.clear_rx();
        }
    }

    pub fn state(&self) -> State {
        self.link.state
    }

    pub fn gateway<T>(
        &mut self,
        rx: [&[u8]; 2],
        max_load: usize,
        free: usize,
        send: impl FnOnce(&[u8]) -> T,
    ) -> Option<(Receive, Transmit<T>)> {
        if !self.online {
            return None;
        }
        let received = self.receive(rx, max_load);
        let sent = self.tx.transmit(free, send);
        self.finish(matches!(sent, Transmit::Submitted(_)));
        Some((received, sent))
    }

    fn receive(&mut self, rx: [&[u8]; 2], max_load: usize) -> Receive {
        rf::receive(rx[0], rx[1], max_load, |packet| {
            let owned = OwnedPacket::try_from(packet).expect("validated RF length");
            if self.key_before_telemetry(packet) {
                self.rx.push_front(owned).is_ok()
            } else {
                self.rx.push_back(owned).is_ok()
            }
        })
    }

    fn key_before_telemetry(&self, packet: Packet<'_>) -> bool {
        self.tagged
            && packet.command == HAS_KEYS
            && !self.rx.is_empty()
            && !self.rx.is_full()
            && self.telemetry_ready()
            && !packet.more
            && rf::incoming(self.side, packet) != Incoming::Reconnect
            && rf::KeyReport::decode(packet.payload).is_ok()
            && self.rx.iter().all(|p| {
                let p = p.packet();
                !p.more
                    && rf::incoming(self.side, p) != Incoming::Reconnect
                    && matches!(
                        (p.command, p.payload),
                        (BATTERY_LEVEL, [_] | [_, _, _]) | (BATTERY_STATUS, [_])
                    )
            })
    }

    fn finish(&mut self, submitted: bool) {
        if self.parked {
            self.clear_rx();
            self.parked = !submitted;
        }
    }

    pub fn service<R: rf::Radio>(
        &mut self,
        radio: &mut R,
    ) -> Result<Option<(Receive, Transmit<()>)>, R::Error> {
        if !self.online {
            return Ok(None);
        }
        let side = self.side;
        let space = &mut self.pending[self.buffered..];
        if !space.is_empty() {
            let read = radio.read(side, space);
            #[cfg(all(feature = "compact-rf", feature = "spi-diagnostics"))]
            if read.is_err() {
                diagnostics::record(side, diagnostics::Event::ReadError);
            }
            self.buffered += read?;
        }
        let data = self.pending;
        let received = self.receive([&data[..self.buffered], &[]], MAX_RF_SIZE + 1);
        self.pending
            .copy_within(received.consumed()..self.buffered, 0);
        self.buffered -= received.consumed();
        Ok(Some((received, self.flush(radio)?)))
    }

    pub fn flush<R: rf::Radio>(&mut self, radio: &mut R) -> Result<Transmit<()>, R::Error> {
        let side = self.side;
        let sent = if !self.online || self.tx.queued() == 0 {
            Ok(Transmit::Idle)
        } else {
            radio
                .free(side)
                .and_then(|free| self.tx.try_transmit(free, |bytes| radio.send(side, bytes)))
        };
        #[cfg(all(feature = "compact-rf", feature = "spi-diagnostics"))]
        if sent.is_err() {
            diagnostics::record(side, diagnostics::Event::SendError);
        }
        self.finish(matches!(sent, Ok(Transmit::Submitted(_))));
        sent
    }

    fn telemetry_ready(&self) -> bool {
        self.online
            && !self.lost
            && self.link.state == State::Connected
            && self.link.handshake == Handshake::Ready
            && !self.link.mismatch
            && !self.link.disconnect
    }

    fn retry_level(&mut self, now: u32) {
        let Some(retry) = &self.level_retry else {
            return;
        };
        if !self.telemetry_ready() {
            self.level_retry = None;
            return;
        }
        let wait = match retry.stage {
            LevelStage::Handover => 100,
            LevelStage::Startup | LevelStage::Last => 1000,
        };
        if now.wrapping_sub(retry.since_ms) < wait || self.tx.queued() != 0 {
            return;
        }
        let request = Packet {
            device: rf::NEURON,
            command: BATTERY_LEVEL,
            payload: &[],
            more: false,
        };
        if self.tx.enqueue(request) == Ok(true) {
            self.level_retry = (!matches!(retry.stage, LevelStage::Last)).then_some(LevelRetry {
                since_ms: now,
                stage: LevelStage::Last,
            });
        }
    }

    fn drain_samples(&mut self, now_ms: u32, battery: &mut Battery, limit: usize) -> usize {
        if !self.telemetry_ready() {
            return 0;
        }
        let (count, received_level) =
            samples::drain(now_ms, &mut self.rx, self.side, battery, limit);
        if received_level {
            self.level_retry = None;
        }
        count
    }

    fn dispatch(
        &mut self,
        now_us: u64,
        hands: &mut Hands,
        battery: &mut Battery,
        cable: bool,
        registered: bool,
        release: Release,
    ) -> Result<Dispatch, Error> {
        if cable {
            self.level_start = Some(LevelStage::Handover);
            self.level_retry = None;
            self.last_keys = None;
        }
        if cable && self.link.state == State::Detached {
            self.parked = release == Release::LatchedLoss;
            if self.parked {
                self.clear_rx();
            }
            return Ok(Dispatch::default());
        }
        let lost = core::mem::take(&mut self.lost) && release == Release::LatchedLoss;
        let packet = self.rx.front().map(OwnedPacket::packet);
        let effects = self.link.step(
            now_us,
            Signals {
                rf: self.online && !lost,
                spi: cable,
                can_send: self.tx.queued() < PIPE_CAPACITY,
                command: packet.map(|p| p.command),
                wrong_device: packet
                    .is_some_and(|p| rf::incoming(self.side, p) == Incoming::Reconnect),
            },
        );
        if release == Release::LatchedLoss
            && registered
            && !cable
            && effects.read
            && matches!(self.link.handshake, Handshake::Wait(_))
            && packet.is_some_and(|p| {
                p.command == IS_ALIVE
                    && p.payload.is_empty()
                    && p.device == rf::side_device(self.side)
            })
        {
            self.link.handshake = Handshake::Probe;
        }
        if self.tagged && effects.callback == Some(CONNECTED) && effects.send.is_none() {
            self.rx.pop_front();
            return Ok(Dispatch::default());
        }
        let handover = packet
            .filter(|_| {
                effects.callback == Some(CONNECTED)
                    && effects.send == Some(CONNECTED)
                    && release == Release::LatchedLoss
                    && !cable
            })
            .and_then(|p| rf::Handover::decode(p.payload));
        if let Some(command) = effects.send {
            let reply = handover.map(|h| h.reply(self.last_keys, self.session.next()));
            let request = Packet {
                device: 0,
                command,
                more: false,
                payload: reply.as_ref().map_or(&[][..], |bytes| bytes.as_slice()),
            };
            self.tx.enqueue(rf::outgoing(self.side, request)?)?;
        }
        let mut callback = effects.callback;
        let mut packet = packet;
        if callback == Some(rf::IDLE_STATUS)
            && self.tagged
            && !cable
            && let Some(p) = packet
            && !p.more
            && let Some(status) = self.session.read_idle(p.payload)
        {
            battery.status_sample(self.side, status);
            if self.last_keys.is_some_and(|keys| keys.rows != [0; ROWS]) {
                callback = Some(HAS_KEYS);
                packet = Some(Packet {
                    command: HAS_KEYS,
                    payload: &[],
                    ..p
                });
            }
        }
        let mut repeated = [0; ROWS];
        let result = match callback {
            Some(CONNECTED) if effects.send == Some(CONNECTED) => {
                self.tagged = handover.is_some();
                let stage = self
                    .level_start
                    .take()
                    .or_else(|| registered.then_some(LevelStage::Handover));
                self.level_retry = stage.filter(|_| self.tagged).map(|stage| LevelRetry {
                    since_ms: (now_us / 1000) as u32,
                    stage,
                });
                if self.tagged {
                    self.session = self.session.next();
                } else {
                    self.last_keys = None;
                }
                if registered && let Some(offer) = handover {
                    self.last_keys = Some(offer.held);
                }
                self.released = if registered {
                    [0; ROWS]
                } else {
                    handover.unwrap_or_default().held.rows
                };
                // A half can lose the acknowledgement before its press reaches us.
                let seen = self.last_keys.map_or([u8::MAX; ROWS], |r| r.rows);
                for ((mask, down), previous) in self
                    .released
                    .iter_mut()
                    .zip(hands.rows(self.side))
                    .zip(seen)
                {
                    *mask &= previous & !down;
                }
                hands.connected(rf::side_device(self.side), false);
                Ok(())
            }
            Some(DISCONNECTED) => {
                hands.disconnected(rf::side_device(self.side));
                if !cable || release != Release::LatchedLoss {
                    battery.disconnected((now_us / 1000) as u32);
                }
                Ok(())
            }
            Some(BATTERY_LEVEL | BATTERY_STATUS) => samples::apply(
                (now_us / 1000) as u32,
                self.side,
                battery,
                packet.expect("battery callback requires a received frame"),
            ),
            Some(HAS_KEYS) => {
                let packet = packet.expect("key callback requires a received frame");
                if self.tagged {
                    rf::KeyReport::decode(packet.payload).and_then(|keys| {
                        if let Some(previous) = self.last_keys {
                            repeated = keys.repeated(previous);
                            for (mask, fresh) in self.released.iter_mut().zip(repeated) {
                                *mask &= !fresh;
                            }
                        }
                        hands.keys_after_handover(
                            Packet {
                                payload: &keys.rows,
                                ..packet
                            },
                            &mut self.released,
                        )?;
                        if !cable {
                            self.last_keys = Some(keys);
                        }
                        Ok(())
                    })
                } else {
                    hands.keys(packet).map(|_| ())
                }
            }
            _ => Ok(()),
        };
        let more = packet.is_some_and(|p| p.more);
        if effects.read {
            self.rx.pop_front();
        }
        if effects.detach {
            self.level_retry = None;
            self.parked |= cable && release == Release::LatchedLoss;
            if release != Release::Stock && effects.callback != Some(DISCONNECTED) {
                hands.detach_rf(self.side);
            }
            self.clear_rx();
            self.tx.clear();
        }
        if callback == Some(BATTERY_LEVEL) && result.is_ok() {
            self.level_retry = None;
        } else if callback != Some(CONNECTED) {
            self.retry_level((now_us / 1000) as u32);
        }
        result.map(|_| Dispatch {
            command: callback,
            more,
            repeated,
        })
    }
}

pub struct Pair {
    pipes: [Pipe; 2],
    hands: Hands,
    release: Release,
    status: [u8; 4],
    saving_mode: u8,
    delivery: RadioLighting,
}

pub struct Turn {
    pub effects: dygma_connection::Effects,
    pub callbacks: [Result<Option<u8>, Error>; 2],
    pub notified: Option<[Result<bool, Error>; 2]>,
}

impl Default for Pair {
    fn default() -> Self {
        Self::new(Release::Stock)
    }
}

impl Pair {
    pub fn new(release: Release) -> Self {
        Self {
            pipes: [Pipe::new(Side::Left), Pipe::new(Side::Right)],
            hands: Hands::default(),
            release,
            status: [0; 4],
            saving_mode: 0,
            delivery: RadioLighting::default(),
        }
    }
    pub fn pipe(&mut self, side: Side) -> &mut Pipe {
        &mut self.pipes[usize::from(side == Side::Right)]
    }

    pub fn disconnect(&mut self, events: &crate::Events, now_ms: u32) {
        let rows = {
            let mut inputs = events.inputs.borrow_mut();
            let wired = inputs.registered();
            for (i, pipe) in self.pipes.iter_mut().enumerate() {
                let side = pipe.side;
                if !wired[i] && self.hands.preferred(side) == Some(rf::side_device(side)) {
                    inputs.battery[i].disconnected(now_ms);
                }
                self.hands.detach_rf(side);
                self.delivery.disconnected(side);
                *pipe = Pipe::new(side);
            }
            inputs.radio(&self.hands, [false; 2])
        };
        events.set_telemetry(events.inputs.borrow().telemetry());
        events.scan_rows(rows, &mut || {});
    }

    pub fn send(&mut self, packet: Packet<'_>) -> [Result<bool, Error>; 2] {
        self.pipes.each_mut().map(|pipe| {
            if pipe.link.handshake != Handshake::Ready {
                return Ok(false);
            }
            match rf::outgoing(pipe.side, packet) {
                Ok(routed) => pipe.tx.enqueue(routed),
                Err(Error::UnexpectedDevice) => Ok(false),
                Err(error) => Err(error),
            }
        })
    }

    pub fn notify_host(
        &mut self,
        signals: dygma_connection::Signals,
        connected: bool,
    ) -> [Result<bool, Error>; 2] {
        let status = signals.host_status(connected);
        self.status = status;
        self.send(dygma_connection::host_frame(&status))
    }

    pub fn step(
        &mut self,
        events: &crate::Events,
        selector: &mut dygma_connection::Selector,
        now_us: u64,
        signals: dygma_connection::Signals,
    ) -> Turn {
        const MODE_LED: u8 = 21;
        const HOST_CONNECTION_STATUS: u8 = 53;
        self.before_reporting(events, now_us);
        let signals = dygma_connection::Signals {
            battery_status: events.inputs.borrow().battery.each_ref().map(|b| b.status),
            ..signals
        };
        let now = (now_us / 1000) as u32;
        let wireless = self.release == Release::LatchedLoss && signals.wireless_board;
        let effects = if wireless {
            selector.step_with_events(now, signals)
        } else {
            selector.step(now, signals)
        };
        if wireless && signals.rf_started && effects.action == Some(dygma_connection::Action::Reset)
        {
            self.disconnect(events, now);
            return Turn {
                effects,
                callbacks: [Ok(None); 2],
                notified: None,
            };
        }
        if effects.refresh_mode != 0 {
            self.delivery.refresh_mode();
        }
        self.status = signals.host_status(selector.host);
        let notified = effects
            .notify_host
            .map(|host| self.notify_host(signals, host));
        let cable = if wireless {
            events.inputs.borrow().plugged_in(signals.connectors)
        } else {
            events.inputs.borrow().registered()
        };
        let callbacks = self.dispatch_sides(events, now_us, cable);
        selector.host_requested |= callbacks.contains(&Ok(Some(HOST_CONNECTION_STATUS)));
        selector.mode_requested |= callbacks.contains(&Ok(Some(MODE_LED)));
        Turn {
            effects,
            callbacks,
            notified,
        }
    }

    fn send_setting(&mut self, device: u8, more: bool, command: u8, value: u8) {
        let _ = self.send(Packet {
            command,
            device,
            more,
            payload: &[value],
        });
    }

    fn use_wired_levels(&self) -> bool {
        self.release != Release::LatchedLoss && self.status[2] != 0 && self.status[1] == 0
    }

    fn brightness(&mut self, events: &crate::Events, levels: Option<[[u8; 2]; 2]>) {
        if self.release == Release::LatchedLoss && events.keyboard.borrow().idle.sleeping() {
            return;
        }
        let both_wired = self.use_wired_levels();
        let levels = levels
            .or_else(|| events.rf.levels.get())
            .unwrap_or(DEFAULT_LEVELS);
        let enabled = !events.display.borrow().disabled();
        let payload = Lighting::brightness_payload(levels, both_wired, enabled);
        let accepted = self.send(Packet {
            device: 0,
            command: BRIGHTNESS,
            more: false,
            payload: &payload,
        });
        self.delivery.broadcast_brightness(
            &mut events.display.borrow_mut(),
            accepted.map(|r| r == Ok(true)),
        );
    }

    fn cancel_sleep(&mut self, events: &crate::Events) {
        if self.release == Release::LatchedLoss && events.display.borrow().radio_sleep_cancelled() {
            for pipe in &mut self.pipes {
                pipe.tx
                    .cancel_front_if(|p| p.command == SLEEP && p.payload.is_empty() && !p.more);
            }
        }
    }

    pub fn poll_lighting(&mut self, events: &crate::Events) -> [Option<Update>; 2] {
        self.cancel_sleep(events);
        let both_wired = self.use_wired_levels();
        self.delivery.service(
            &mut events.display.borrow_mut(),
            self.status[0] != 0,
            both_wired,
            |side, packet| {
                let pipe = &mut self.pipes[usize::from(side == Side::Right)];
                if pipe.link.handshake != Handshake::Ready || pipe.tx.queued() != 0 {
                    return false;
                }
                let frame = rf::outgoing(side, packet).expect("lighting target matches pipe");
                pipe.tx.enqueue(frame).expect("lighting fits one slot")
            },
        )
    }

    fn dispatch_sides(
        &mut self,
        events: &crate::Events,
        now_us: u64,
        cable: [bool; 2],
    ) -> [Result<Option<u8>, Error>; 2] {
        let registered = events.inputs.borrow().registered();
        let mut repeats = dygma_split_link::Matrix::default();
        let callbacks = core::array::from_fn(|i| {
            let Dispatch {
                command: result,
                more,
                repeated,
            } = self.pipes[i].dispatch(
                now_us,
                &mut self.hands,
                &mut events.inputs.borrow_mut().battery[i],
                cable[i],
                registered[i],
                self.release,
            )?;
            let side = self.pipes[i].side;
            if repeated != [0; ROWS] {
                repeats.update(side, repeated);
            }
            if result == Some(CONNECTED) {
                let fresh = self
                    .pipes
                    .each_mut()
                    .map(|pipe| core::mem::take(&mut pipe.fresh));
                if self.release == Release::LatchedLoss {
                    if registered[i] && !cable[i] {
                        events
                            .inputs
                            .borrow_mut()
                            .rf_takeover(i, (now_us / 1000) as u32);
                    }
                    events.rescan.set(true);
                } else if fresh.contains(&true) {
                    events
                        .keyboard
                        .borrow_mut()
                        .half_connected((now_us / 1000) as u32, |out| events.output(out));
                    events.rescan.set(true);
                } else {
                    events.enable_lighting();
                }
                self.delivery
                    .connected(side, events.keyboard.borrow().idle.sleeping());
                let status = self.status;
                for packet in dygma_connection::connection_frames(&status) {
                    let _ = self.send(packet);
                }
                self.brightness(events, None);
                self.send_setting(
                    rf::side_device(self.pipes[i].side),
                    more,
                    BATTERY_SAVING,
                    self.saving_mode,
                );
            } else if result == Some(DISCONNECTED) {
                self.delivery.disconnected(side);
                self.brightness(events, None);
            } else if result == Some(RETRY_LAYERS) {
                self.delivery.retry(side);
            }
            Ok(result)
        });
        let rows = events
            .inputs
            .borrow_mut()
            .radio(&self.hands, callbacks.map(|c| c == Ok(Some(HAS_KEYS))));
        events.set_telemetry(events.inputs.borrow().telemetry());
        let repeated = repeats.rows();
        if repeated != [0; ROWS] {
            let released = core::array::from_fn(|i| events.scanned[i].get() & !repeated[i]);
            events.scan_rows(released, &mut || {});
        }
        events.scan_rows(rows, &mut || {});
        self.cancel_sleep(events);
        callbacks
    }

    fn before_reporting(&mut self, events: &crate::Events, now_us: u64) {
        self.saving_mode = events.rf.mode.get();
        while let Some(edit) = events.rf.edits.borrow_mut().pop_front() {
            match edit {
                SideEvent::BatterySaving(mode) => self.send_setting(0, false, BATTERY_SAVING, mode),
                SideEvent::Keyscan(interval) => {
                    self.send_setting(0, false, KEYSCAN_INTERVAL, interval)
                }
                SideEvent::Brightness(levels) => self.brightness(events, Some(levels)),
                SideEvent::BatteryStatus(_) => unreachable!(),
            }
        }
        if events
            .inputs
            .borrow_mut()
            .before_reporting((now_us / 1000) as u32)
        {
            let _ = self.send(Packet {
                device: 0,
                command: BATTERY_STATUS,
                more: false,
                payload: &[],
            });
        }
    }

    /// Optional extra work after both hands have had their ordinary turn.
    pub fn drain_telemetry(&mut self, events: &crate::Events, extra_per_hand: usize) -> [usize; 2] {
        let mut inputs = events.inputs.borrow_mut();
        let registered = inputs.registered();
        let counts = core::array::from_fn(|i| {
            if registered[i] {
                return 0;
            }
            self.pipes[i].drain_samples(inputs.now_ms(), &mut inputs.battery[i], extra_per_hand)
        });
        if counts != [0; 2] {
            events.set_telemetry(inputs.telemetry());
        }
        counts
    }

    pub fn poll_usb(
        &mut self,
        events: &crate::Events,
        now_us: u64,
    ) -> [Result<Option<u8>, Error>; 2] {
        self.before_reporting(events, now_us);
        self.dispatch_sides(events, now_us, [false; 2])
    }
}

#[cfg(all(test, feature = "compact-rf", feature = "spi-diagnostics"))]
#[test]
fn rf_snapshot_keeps_gateway_events_and_io_errors_separate() {
    use diagnostics::{Event, append, record};
    struct Fault;
    impl rf::Radio for Fault {
        type Error = ();
        fn read(&mut self, _: Side, _: &mut [u8]) -> Result<usize, ()> {
            Err(())
        }
        fn free(&mut self, _: Side) -> Result<usize, ()> {
            Ok(64)
        }
        fn send(&mut self, _: Side, _: &[u8]) -> Result<(), ()> {
            Err(())
        }
    }
    let mut out = [0xaa; 176];
    let mut left = Pipe::new(Side::Left);
    let mut right = Pipe::new(Side::Right);
    record(Side::Left, Event::Connected);
    record(Side::Right, Event::Disconnected);
    left.set_online(true);
    right.set_online(true);
    assert!(left.service(&mut Fault).is_err());
    assert!(
        right
            .tx
            .enqueue(Packet {
                device: 0,
                command: IS_ALIVE,
                more: false,
                payload: &[]
            })
            .unwrap()
    );
    assert!(right.flush(&mut Fault).is_err());
    assert_eq!(right.tx.queued(), 1);
    assert_eq!(append(&mut out, 160), 176);
    assert_eq!(out[..160], [0xaa; 160]);
    assert_eq!(out[160..], [1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0]);
}
