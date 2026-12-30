use crate::{
    Matrix,
    battery::{Filter, policy},
    delivery::Delivery,
    half_lighting::{HalfLighting, RETRY_LAYERS},
};
use dygma_protocol::spi::{WIRED_NEURON, WIRELESS_NEURON};
use dygma_protocol::{BATTERY_SAVING, Error, HAS_KEYS, MAX_PAYLOAD, Packet, SLOT_SIZE, Side};
use keyboard_engine::{delivery::Display, lighting::Lighting};

const PROBE_MS: u32 = 100;
pub const REJOIN_MS: u32 = 12;
pub const DISCONNECT_MS: u32 = 1000;
const IS_ALIVE: u8 = 1;
const CONNECTED: u8 = 2;
const DISCONNECTED: u8 = 3;
const VERSION: u8 = 6;
pub const KEYSCAN_INTERVAL: u8 = 11;
pub const BATTERY_LEVEL: u8 = 40;
pub const BATTERY_STATUS: u8 = 41;
const CONFIGURATION: u8 = 51;
pub(crate) const HOST_CONNECTION: u8 = 52;
const HOST_CONNECTION_STATUS: u8 = 53;

pub use keyboard_links::{Info, Port, Sample, Telemetry};

enum Phase {
    Waiting { sent_ms: Option<u32>, fresh: bool },
    Connected(Option<Reply>),
}

// Each earlier reply implies all later replies, so repeated requests coalesce.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reply {
    Ack,
    Configuration,
    HostStatus,
}

struct Peer {
    side: Side,
    phase: Phase,
    info: Info,
    fast: bool,
    rejoining_since: Option<u32>,
    #[cfg(feature = "rf-replay")]
    reported_keys: bool,
    interval_pending: bool,
    saving_pending: bool,
    lighting: Delivery,
    status_filter: Filter,
}

impl Peer {
    fn new(side: Side, fresh: bool) -> Self {
        Self {
            side,
            phase: Phase::Waiting {
                sent_ms: None,
                fresh,
            },
            info: Info {
                connected: true,
                ..Info::default()
            },
            fast: false,
            rejoining_since: None,
            #[cfg(feature = "rf-replay")]
            reported_keys: false,
            interval_pending: false,
            saving_pending: false,
            lighting: Delivery::default(),
            status_filter: Filter::default(),
        }
    }

    fn report_status(&mut self, status: u8) {
        let status = crate::battery::reading(status);
        if self.status_filter.observe(policy(self.side), status) {
            self.info.status = status;
        }
    }
}

pub type Wired = Peers<false>;

#[derive(Default)]
pub struct Peers<const WIRED_ONLY: bool> {
    #[cfg(feature = "rf-replay")]
    advertising: Option<crate::half_lighting::PairingLights>,
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub(crate) samples: [Option<Sample>; 2],
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pairing: Option<(dygma_protocol::rf::Address, [bool; 2])>,
    now_ms: u32,
    ports: [Option<Peer>; 2],
    activity_ms: [Option<u32>; 2],
    matrix: Matrix,
    host_connected: bool,
    both_wired: bool,
    interval: [u8; 1],
    saving: Option<[u8; 1]>,
}

impl<const WIRED_ONLY: bool> Peers<WIRED_ONLY> {
    const AFTER_ACK: Reply = if WIRED_ONLY {
        Reply::HostStatus
    } else {
        Reply::Configuration
    };

    #[cfg(feature = "rf-replay")]
    pub(crate) fn advertise_bluetooth(
        &mut self,
        channel: Option<crate::half_lighting::PairingLights>,
    ) -> bool {
        if self.advertising == channel {
            return false;
        }
        self.advertising = channel;
        self.refresh_modes();
        true
    }

    #[cfg(feature = "rf-replay")]
    pub(crate) fn refresh_modes(&mut self) {
        for peer in self.ports.iter_mut().flatten() {
            peer.lighting.mode();
        }
    }

    #[cfg(all(
        feature = "rf-replay",
        any(not(target_os = "none"), feature = "dock-replay")
    ))]
    pub(crate) fn refresh_dock_host(&mut self, port: Port) {
        if let Some(peer) = &mut self.ports[port.index()]
            && let Phase::Connected(next) = &mut peer.phase
        {
            next.get_or_insert(Reply::HostStatus);
            peer.lighting.mode();
            peer.lighting.brightness();
        }
    }

    #[cfg(feature = "rf-replay")]
    pub(crate) fn reported_columns(&self) -> u16 {
        let mut mask = 0;
        for peer in self.ports.iter().flatten() {
            if peer.reported_keys {
                mask |= match peer.side {
                    Side::Left => 0x00ff,
                    Side::Right => 0xff00,
                };
            }
        }
        mask
    }

    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub(crate) fn take_samples(&mut self) -> (u32, [Option<Sample>; 2]) {
        (self.now_ms, core::mem::take(&mut self.samples))
    }
    pub fn telemetry(&self) -> Telemetry {
        let mut telemetry = Telemetry::default();
        for peer in self.ports.iter().flatten() {
            match peer.side {
                Side::Left => telemetry.left = peer.info,
                Side::Right => telemetry.right = peer.info,
            }
        }
        telemetry
    }

    pub fn matrix(&self) -> &Matrix {
        &self.matrix
    }

    pub fn bound(&self, port: Port) -> Option<Side> {
        self.ports[port.index()].as_ref().map(|p| p.side)
    }

    pub fn connected(&self, port: Port) -> Option<Side> {
        let peer = self.ports[port.index()].as_ref()?;
        matches!(peer.phase, Phase::Connected(_)).then_some(peer.side)
    }

    pub fn set_host_connected(&mut self, connected: bool) {
        if self.host_connected != connected {
            self.host_connected = connected;
            for peer in self.ports.iter_mut().flatten() {
                peer.lighting.brightness();
                peer.lighting.mode();
            }
            self.broadcast(Reply::HostStatus);
        }
    }

    /// True when both side reset inputs are high.
    pub fn set_both_wired(&mut self, wired: bool) {
        if self.both_wired != wired {
            self.both_wired = wired;
            #[cfg(any(feature = "host-model", feature = "rf-replay"))]
            self.pairing.take();
            for peer in self.ports.iter_mut().flatten() {
                peer.lighting.brightness();
                if wired {
                    peer.lighting.set_sleep(false);
                }
            }
            self.broadcast(Reply::HostStatus);
        }
    }

    fn broadcast(&mut self, reply: Reply) {
        for peer in self.ports.iter_mut().flatten() {
            if let Phase::Connected(next) = &mut peer.phase {
                *next = Some(reply.min(next.unwrap_or(reply)));
            }
        }
    }

    pub(crate) fn reset_port(&mut self, port: Port) {
        self.activity_ms[port.index()] = None;
        self.disconnect(port);
    }

    pub fn disconnect(&mut self, port: Port) {
        if let Some(peer) = self.ports[port.index()].take() {
            #[cfg(any(feature = "host-model", feature = "rf-replay"))]
            self.pairing.take();
            #[cfg(any(feature = "host-model", feature = "rf-replay"))]
            if matches!(peer.phase, Phase::Connected(_)) {
                self.samples[usize::from(peer.side == Side::Right)] = Some(Sample::Disconnect);
            }
            self.matrix.release(peer.side);
        }
    }

    pub fn tick(&mut self, now_ms: u32) -> [bool; 2] {
        self.now_ms = now_ms;
        [Port::One, Port::Two].map(|port| {
            if let Some(peer) = &mut self.ports[port.index()]
                && peer
                    .rejoining_since
                    .is_some_and(|start| now_ms.wrapping_sub(start) >= REJOIN_MS)
            {
                peer.rejoining_since = None;
                self.matrix.release(peer.side);
            }
            let timeout = self.disconnect_ms(port);
            let last = &mut self.activity_ms[port.index()];
            if last.is_some_and(|t| now_ms.wrapping_sub(t) >= timeout) {
                *last = None;
                self.disconnect(port);
                return true;
            }
            false
        })
    }

    pub(crate) fn disconnect_ms(&self, port: Port) -> u32 {
        if self.ports[port.index()]
            .as_ref()
            .is_some_and(|peer| peer.fast)
        {
            dygma_protocol::FAST_DISCONNECT_MS
        } else {
            DISCONNECT_MS
        }
    }

    pub(crate) fn last_activity(&self, port: Port) -> Option<u32> {
        self.activity_ms[port.index()]
    }

    pub fn activity(&mut self, port: Port, now_ms: u32) -> [bool; 2] {
        let expired = self.tick(now_ms);
        self.activity_ms[port.index()] = Some(now_ms);
        expired
    }

    pub fn receive(&mut self, port: Port, now_ms: u32, packet: Packet<'_>) -> Result<(), Error> {
        self.activity(port, now_ms);
        self.receive_slot(port, packet, |_, _| {})
    }

    pub(crate) fn receive_slot(
        &mut self,
        port: Port,
        packet: Packet<'_>,
        connected: impl FnOnce(bool, u32),
    ) -> Result<(), Error> {
        let side = match packet.device {
            1 => Side::Left,
            2 => Side::Right,
            _ => return Err(Error::UnexpectedDevice),
        };
        let keys = if packet.command == HAS_KEYS {
            Some(packet.key_state()?.1)
        } else {
            None
        };
        let Some(peer) = &mut self.ports[port.index()] else {
            if self.ports.iter().flatten().any(|peer| peer.side == side) {
                return Err(Error::UnexpectedDevice);
            }
            if packet.command != DISCONNECTED {
                self.ports[port.index()] = Some(Peer::new(side, true));
            }
            return Ok(());
        };
        if side != peer.side {
            self.disconnect(port);
            return Err(Error::UnexpectedDevice);
        }
        match (&peer.phase, packet.command) {
            (_, DISCONNECTED) => self.disconnect(port),
            (
                Phase::Waiting {
                    sent_ms: Some(_),
                    fresh,
                },
                CONNECTED,
            ) => {
                peer.fast = packet.payload == dygma_protocol::FAST_WIRED;
                if !peer.fast && peer.rejoining_since.take().is_some() {
                    self.matrix.release(side);
                }
                connected(*fresh, self.now_ms);
                peer.phase = Phase::Connected(Some(Reply::Ack));
                peer.saving_pending = self.saving.is_some();
                peer.lighting.start();
                self.broadcast(Self::AFTER_ACK);
            }
            (Phase::Connected(_), CONNECTED) => connected(false, self.now_ms),
            (Phase::Connected(_), IS_ALIVE) => {
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                self.pairing.take();
                let mut next = Peer::new(side, false);
                if peer.fast {
                    // A retry is not a key release. Keep the first deadline across retries.
                    next.fast = true;
                    next.rejoining_since = peer.rejoining_since.or(Some(self.now_ms));
                } else {
                    self.matrix.release(side);
                }
                *peer = next;
            }
            (Phase::Connected(_), RETRY_LAYERS) => {
                if !packet.payload.is_empty() {
                    return Err(Error::InvalidLength);
                }
                peer.lighting.retry();
            }
            (Phase::Connected(_), HOST_CONNECTION_STATUS | 21) => {
                if packet.command == HOST_CONNECTION_STATUS {
                    self.broadcast(Reply::HostStatus);
                } else if packet.payload != [0] {
                    return Err(Error::InvalidLength);
                }
                if self.host_connected {
                    for peer in self.ports.iter_mut().flatten() {
                        peer.lighting.mode();
                    }
                }
            }
            (Phase::Connected(_), BATTERY_LEVEL) => {
                let (level, mv) = crate::battery::level(packet.payload)?;
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                {
                    self.samples[usize::from(side == Side::Right)] = Some(Sample::Level(level, mv));
                }
                peer.info.level = crate::battery::reading(level);
                peer.info.millivolts = mv;
            }
            (Phase::Connected(_), BATTERY_STATUS) => {
                let [status] = packet.payload else {
                    return Err(Error::InvalidLength);
                };
                peer.report_status(*status);
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                {
                    self.samples[usize::from(side == Side::Right)] =
                        Some(Sample::Status(crate::battery::reading(*status)));
                }
            }
            (Phase::Connected(_), VERSION) => {
                let bytes = packet
                    .payload
                    .try_into()
                    .map_err(|_| Error::InvalidLength)?;
                peer.info.version = Some(u32::from_le_bytes(bytes));
            }
            (Phase::Connected(_), _) => {
                if let Some(rows) = keys {
                    peer.rejoining_since = None;
                    #[cfg(feature = "rf-replay")]
                    {
                        peer.reported_keys = true;
                    }
                    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                    {
                        self.samples[usize::from(side == Side::Right)] = Some(Sample::Keys);
                    }
                    self.matrix.update(side, rows);
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn mark_lighting(&mut self, display: &mut Display) {
        let dirty = core::mem::take(&mut display.dirty);
        let sleep = display.sleep.take();
        if dirty != 0 || sleep.is_some() {
            for peer in self.ports.iter_mut().flatten() {
                peer.lighting.mark(dirty);
                if let Some(requested) = sleep
                    && matches!(peer.phase, Phase::Connected(_))
                {
                    peer.lighting.set_sleep(requested && !self.both_wired);
                }
            }
        }
    }

    pub(crate) fn has_lighting(&self, port: Port, state: &Lighting) -> bool {
        self.ports[port.index()].as_ref().is_some_and(|peer| {
            if !matches!(peer.phase, Phase::Connected(_)) {
                return false;
            }
            #[cfg(feature = "rf-replay")]
            if self.advertising.is_some() {
                return peer.lighting.next_status().is_some();
            }
            peer.lighting
                .available(self.host_connected && state.mode_available())
                != 0
        })
    }

    pub(crate) fn lighting_slot(
        &mut self,
        port: Port,
        state: &Lighting,
        cable_power: bool,
    ) -> Option<[u8; SLOT_SIZE]> {
        let peer = self.ports[port.index()].as_mut()?;
        #[cfg(feature = "rf-replay")]
        let (update, more) = if self.advertising.is_some() {
            peer.lighting.next_status()?
        } else {
            peer.lighting.next_lighting(self.host_connected, state)?
        };
        #[cfg(not(feature = "rf-replay"))]
        let (update, more) = peer.lighting.next_lighting(self.host_connected, state)?;
        #[cfg(feature = "rf-replay")]
        if let (Some(channel), crate::half_lighting::Update::Mode) = (self.advertising, update) {
            let slot = crate::half_lighting::advertising_slot(channel, more)?;
            peer.lighting.sent(update);
            return Some(slot);
        }
        let mut bytes = [0; MAX_PAYLOAD];
        let mut packet = state.packet(
            peer.side,
            update,
            cable_power,
            self.host_connected,
            more,
            &mut bytes,
        )?;
        if WIRED_ONLY {
            packet.device = WIRED_NEURON;
        }
        let slot = packet.to_spi_slot().ok()?;
        peer.lighting.sent(update);
        Some(slot)
    }

    pub fn set_battery_saving(&mut self, mode: u8) {
        if self.saving == Some([mode]) {
            return;
        }
        self.saving = Some([mode]);
        for peer in self.ports.iter_mut().flatten() {
            peer.saving_pending = matches!(peer.phase, Phase::Connected(_));
        }
    }

    pub fn set_keyscan_interval(&mut self, value: u8) {
        self.interval = [value];
        for peer in self.ports.iter_mut().flatten() {
            peer.interval_pending = matches!(peer.phase, Phase::Connected(_));
        }
    }

    fn host_status(&self) -> &'static [u8; 4] {
        if WIRED_ONLY {
            return if self.host_connected {
                &[1, 0, 1, 1]
            } else {
                &[0, 0, 1, 1]
            };
        }
        const STATUS: [[[u8; 4]; 2]; 2] =
            [[[0, 0, 0, 0], [0, 0, 1, 0]], [[1, 0, 0, 0], [1, 0, 1, 0]]];
        &STATUS[self.host_connected as usize][self.both_wired as usize]
    }

    fn next_packet<'a>(
        peer: &Peer,
        now_ms: u32,
        status: &'static [u8; 4],
        interval: &'a [u8; 1],
        saving: &'a Option<[u8; 1]>,
    ) -> Option<Packet<'a>> {
        let (command, payload, more): (u8, &[u8], bool) = match peer.phase {
            Phase::Waiting { sent_ms, .. }
                if sent_ms.is_none_or(|t| now_ms.wrapping_sub(t) >= PROBE_MS) =>
            {
                (IS_ALIVE, &[], false)
            }
            Phase::Connected(Some(Reply::Ack)) => (CONNECTED, &[], true),
            Phase::Connected(Some(Reply::Configuration)) => (CONFIGURATION, &[0], true),
            Phase::Connected(Some(Reply::HostStatus)) => (
                HOST_CONNECTION,
                status,
                peer.interval_pending || peer.saving_pending,
            ),
            Phase::Connected(None) if peer.interval_pending => {
                (KEYSCAN_INTERVAL, interval, peer.saving_pending)
            }
            Phase::Connected(None) if peer.saving_pending => {
                (BATTERY_SAVING, saving.as_ref()?, false)
            }
            _ => return None,
        };
        Some(Packet {
            command,
            device: if WIRED_ONLY {
                WIRED_NEURON
            } else {
                WIRELESS_NEURON
            },
            more,
            payload,
        })
    }

    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub(crate) fn request_rf_pairing(&mut self, address: dygma_protocol::rf::Address) -> bool {
        if !self.both_wired
            || self
                .pairing
                .is_some_and(|(_, pending)| pending != [false; 2])
            || !self.ports.iter().all(|p| {
                p.as_ref()
                    .is_some_and(|peer| matches!(peer.phase, Phase::Connected(None)))
            })
        {
            return false;
        }
        self.pairing = Some((address, [true; 2]));
        true
    }

    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    fn pairing_packet(address: &dygma_protocol::rf::Address) -> Packet<'_> {
        Packet {
            command: dygma_protocol::rf::RF_ADDRESS,
            device: WIRELESS_NEURON,
            payload: address.bytes(),
            more: false,
        }
    }

    pub fn peek(&self, port: Port) -> Option<Packet<'_>> {
        #[cfg(any(feature = "host-model", feature = "rf-replay"))]
        if let Some((address, pending)) = &self.pairing
            && pending[port.index()]
        {
            return Some(Self::pairing_packet(address));
        }
        Self::next_packet(
            self.ports[port.index()].as_ref()?,
            self.now_ms,
            self.host_status(),
            &self.interval,
            &self.saving,
        )
    }

    pub fn pop(&mut self, port: Port) -> Option<Packet<'_>> {
        let status = self.host_status();
        #[cfg(any(feature = "host-model", feature = "rf-replay"))]
        if let Some((address, pending)) = &mut self.pairing
            && core::mem::take(&mut pending[port.index()])
        {
            return Some(Self::pairing_packet(address));
        }
        let peer = self.ports[port.index()].as_mut()?;
        let packet = Self::next_packet(peer, self.now_ms, status, &self.interval, &self.saving)?;
        match &mut peer.phase {
            Phase::Waiting { sent_ms, .. } => *sent_ms = Some(self.now_ms),
            Phase::Connected(None) if peer.interval_pending => peer.interval_pending = false,
            Phase::Connected(None) => peer.saving_pending = false,
            Phase::Connected(next) => {
                *next = match next {
                    Some(Reply::Ack) => Some(Self::AFTER_ACK),
                    Some(Reply::Configuration) => Some(Reply::HostStatus),
                    _ => None,
                };
            }
        }
        Some(packet)
    }
}

#[cfg(all(
    feature = "rf-replay",
    any(not(target_os = "none"), feature = "dock-replay")
))]
impl Wired {
    pub(crate) const RELAY_PROBE_MS: u32 = PROBE_MS;

    pub(crate) fn showing_menu(&self) -> bool {
        self.advertising.is_some()
    }

    pub(crate) fn relay_response(&mut self, port: Port, side: Side, sent: u32) {
        if self.bound(port).is_none() {
            let mut peer = Peer::new(side, true);
            peer.phase = Phase::Waiting {
                sent_ms: Some(sent),
                fresh: true,
            };
            self.ports[port.index()] = Some(peer);
        }
    }
}
