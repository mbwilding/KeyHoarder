//! Host replay of two RF links, from gateway queues to keyboard callbacks.
use super::{
    hands::Hands,
    link::{Backend, CONNECTED, DISCONNECTED, Handshake, Link, Signals, State},
};
use core::cell::{Cell, RefCell};
use defy_core::focus::SideEvent;
use defy_core::{
    Matrix,
    battery::Battery,
    delivery::radio::RadioLighting,
    lighting::{Lighting, RETRY_LAYERS, Update},
    wired::{BATTERY_LEVEL, BATTERY_STATUS, Info, KEYSCAN_INTERVAL, Telemetry},
};
use defy_protocol::{
    Error, HAS_KEYS, Packet, SLOT_SIZE, Side,
    rf::{self, Incoming, QUEUE_CAPACITY, Receive, Transmit, Transmitter},
};
use heapless::Deque;

const BATTERY_SAVING: u8 = 42;

#[derive(Default)]
pub(crate) struct FocusEvents {
    clock: Cell<u32>,
    requests: [Cell<Option<u32>>; 2],
    mode: Cell<u8>,
    levels: Cell<Option<[[u8; 2]; 2]>>,
    edits: RefCell<Deque<SideEvent, QUEUE_CAPACITY>>,
}

impl FocusEvents {
    pub(crate) fn load(&self, focus: &defy_core::focus::Focus) {
        self.mode.set(focus.saving_mode());
        self.levels.set(Some(focus.brightness()));
    }

    pub(crate) fn record(&self, event: &SideEvent) {
        match *event {
            SideEvent::BatteryStatus(side) => {
                self.requests[usize::from(side == Side::Right)].set(Some(self.clock.get()));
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

pub struct Pipe {
    side: Side,
    online: bool,
    lost: bool,
    link: Link,
    battery: Battery,
    rx: Deque<[u8; SLOT_SIZE], QUEUE_CAPACITY>,
    tx: Transmitter,
}

impl Pipe {
    fn new(side: Side) -> Self {
        let mut link = Link::default();
        link.enable(Backend::Rf);
        Self {
            side,
            online: false,
            lost: false,
            link,
            battery: Battery::default(),
            rx: Deque::new(),
            tx: Transmitter::default(),
        }
    }

    pub fn set_online(&mut self, online: bool) {
        self.lost |= self.online && !online;
        self.online = online;
        self.tx.set_connected(online);
        if !online {
            self.rx.clear();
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
        let received = rf::receive(rx[0], rx[1], max_load, |packet| {
            self.rx
                .push_back(packet.to_spi_slot().expect("decoded frame fits one slot"))
                .is_ok()
        });
        Some((received, self.tx.transmit(free, send)))
    }

    fn dispatch(
        &mut self,
        now_us: u64,
        hands: &mut Hands,
        release: Release,
    ) -> Result<(Option<u8>, bool), Error> {
        let lost = core::mem::take(&mut self.lost) && release == Release::LatchedLoss;
        let packet = self.rx.front().map(Packet::from_spi_slot).transpose()?;
        let effects = self.link.step(
            now_us,
            Signals {
                rf: self.online && !lost,
                spi: false,
                can_send: self.tx.queued() < QUEUE_CAPACITY,
                command: packet.map(|p| p.command),
                wrong_device: packet
                    .is_some_and(|p| rf::incoming(self.side, p) == Incoming::Reconnect),
            },
        );
        if let Some(command) = effects.send {
            let request = Packet {
                device: 0,
                command,
                more: false,
                payload: &[],
            };
            self.tx.enqueue(rf::outgoing(self.side, request)?)?;
        }
        let result = match effects.callback {
            Some(CONNECTED) => {
                hands.connected(rf::side_device(self.side), false);
                Ok(())
            }
            Some(DISCONNECTED) => {
                hands.disconnected(rf::side_device(self.side));
                self.battery.disconnected((now_us / 1000) as u32);
                Ok(())
            }
            Some(BATTERY_LEVEL | BATTERY_STATUS) => {
                let packet = packet.expect("battery callback requires a received frame");
                match (packet.command, packet.payload) {
                    (BATTERY_LEVEL, [level] | [level, _, _]) => {
                        self.battery.level_sample(*level);
                        Ok(())
                    }
                    (BATTERY_STATUS, [status]) => {
                        self.battery.status_sample(self.side, *status);
                        Ok(())
                    }
                    _ => Err(Error::InvalidLength),
                }
            }
            Some(HAS_KEYS) => hands
                .keys(packet.expect("key callback requires a received frame"))
                .map(|_| ()),
            _ => Ok(()),
        };
        let more = packet.is_some_and(|p| p.more);
        if effects.read {
            self.rx.pop_front();
        }
        if effects.detach {
            if release != Release::Stock && effects.callback != Some(DISCONNECTED) {
                hands.detach_rf(self.side);
            }
            self.rx.clear();
            self.tx.clear();
        }
        result.map(|_| (effects.callback, more))
    }
}

pub struct Pair {
    pipes: [Pipe; 2],
    hands: Hands,
    release: Release,
    status: [u8; 4],
    saving_mode: u8,
    lighting: Lighting,
    delivery: RadioLighting,
}

pub struct Turn {
    pub effects: super::Effects,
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
            lighting: Lighting::default(),
            delivery: RadioLighting::default(),
        }
    }
    pub fn pipe(&mut self, side: Side) -> &mut Pipe {
        &mut self.pipes[usize::from(side == Side::Right)]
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
        signals: super::Signals,
        connected: bool,
    ) -> [Result<bool, Error>; 2] {
        let status = signals.host_status(connected);
        self.status = status;
        self.send(super::host_frame(&status))
    }

    pub fn step(
        &mut self,
        selector: &mut super::Selector,
        now_us: u64,
        signals: super::Signals,
    ) -> Turn {
        const MODE_LED: u8 = 21;
        const HOST_CONNECTION_STATUS: u8 = 53;
        self.before_reporting(now_us);
        let signals = super::Signals {
            battery_status: self.pipes.each_ref().map(|p| p.battery.status),
            ..signals
        };
        let effects = selector.step((now_us / 1000) as u32, signals);
        if effects.refresh_mode != 0 {
            self.delivery.refresh_mode();
        }
        self.status = signals.host_status(selector.host);
        let notified = effects
            .notify_host
            .map(|host| self.notify_host(signals, host));
        let callbacks = self.dispatch_sides(now_us);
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

    pub fn dispatch(&mut self, now_us: u64) -> [Result<Option<u8>, Error>; 2] {
        self.before_reporting(now_us);
        self.dispatch_sides(now_us)
    }

    fn brightness(&mut self) {
        let mut buf = [0; defy_protocol::MAX_PAYLOAD];
        let both_wired = self.status[2] != 0 && self.status[1] == 0;
        let packet = self
            .lighting
            .packet(
                Side::Left,
                Update::Brightness,
                both_wired,
                true,
                false,
                &mut buf,
            )
            .unwrap();
        let _ = self.send(Packet {
            device: 0,
            ..packet
        });
    }

    pub fn poll_lighting(&mut self, events: &crate::Events) -> [Option<Update>; 2] {
        let both_wired = self.status[2] != 0 && self.status[1] == 0;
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

    fn dispatch_sides(&mut self, now_us: u64) -> [Result<Option<u8>, Error>; 2] {
        core::array::from_fn(|i| {
            let (result, more) = self.pipes[i].dispatch(now_us, &mut self.hands, self.release)?;
            let side = self.pipes[i].side;
            if result == Some(CONNECTED) {
                self.delivery.connected(side);
                let status = self.status;
                for packet in super::connection_frames(&status) {
                    let _ = self.send(packet);
                }
                self.lighting.disabled = false;
                self.brightness();
                self.send_setting(
                    rf::side_device(self.pipes[i].side),
                    more,
                    BATTERY_SAVING,
                    self.saving_mode,
                );
            } else if result == Some(DISCONNECTED) {
                self.delivery.disconnected(side);
                self.brightness();
            } else if result == Some(RETRY_LAYERS) {
                self.delivery.retry(side);
            }
            Ok(result)
        })
    }

    fn before_reporting(&mut self, now_us: u64) {
        let refresh = self
            .pipes
            .each_mut()
            .map(|p| p.battery.tick(p.side, (now_us / 1000) as u32));
        if refresh.contains(&true) {
            let _ = self.send(Packet {
                device: 0,
                command: BATTERY_STATUS,
                more: false,
                payload: &[],
            });
        }
    }

    pub fn telemetry(&self) -> Telemetry {
        let [left, right] = self.pipes.each_ref().map(|p| {
            let device = self.hands.preferred(p.side);
            Info {
                wireless_device: device,
                connected: device.is_some(),
                level: Some(p.battery.level),
                status: Some(p.battery.status),
                version: None,
            }
        });
        Telemetry { left, right }
    }

    pub fn poll_usb(
        &mut self,
        events: &crate::Events,
        now_us: u64,
    ) -> [Result<Option<u8>, Error>; 2] {
        for (pipe, request) in self.pipes.iter_mut().zip(&events.rf.requests) {
            if let Some(time) = request.take() {
                pipe.battery.request_status(time);
            }
        }
        self.saving_mode = events.rf.mode.get();
        self.lighting.disabled = events.display.borrow().disabled();
        while let Some(edit) = events.rf.edits.borrow_mut().pop_front() {
            match edit {
                SideEvent::BatterySaving(mode) => self.send_setting(0, false, BATTERY_SAVING, mode),
                SideEvent::Keyscan(interval) => {
                    self.send_setting(0, false, KEYSCAN_INTERVAL, interval)
                }
                SideEvent::Brightness(levels) => {
                    [self.lighting.brightness, self.lighting.wireless] = levels;
                    self.brightness();
                }
                SideEvent::BatteryStatus(_) => unreachable!(),
            }
        }
        if let Some(levels) = events.rf.levels.get() {
            [self.lighting.brightness, self.lighting.wireless] = levels;
        }
        let callbacks = self.dispatch(now_us);
        events.rf.clock.set((now_us / 1000) as u32);
        let rows = events.inputs.borrow_mut().radio(
            self.telemetry(),
            self.matrix().rows(),
            callbacks.map(|c| c == Ok(Some(HAS_KEYS))),
        );
        events.telemetry.set(events.inputs.borrow().telemetry());
        events.scan_rows(rows, &mut || {});
        callbacks
    }

    pub fn matrix(&self) -> Matrix {
        self.hands.matrix()
    }
}
