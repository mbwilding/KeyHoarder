use super::*;
use crate::coprocessor::MAX_FRAME;
use interrupts::Interrupts;

#[derive(Default, Debug, PartialEq)]
pub(super) enum KeyAck {
    #[default]
    Normal,
    DelayNext,
    DropNext,
    Truncate(usize),
    Pending,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) enum Phase {
    #[default]
    Status,
    Grant,
    Write,
    Confirm,
    Read,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Fault {
    SkipGrant,
    Restart(Phase),
    ForwardAndRestart(Phase),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum VersionReply {
    #[default]
    Normal,
    Silent,
    Full,
    Backlog {
        free: usize,
        stale_status: bool,
    },
    Delayed,
}

#[derive(Default)]
pub(in crate::board::tests) struct Bus {
    pub(in crate::board::tests) sleep: Option<u32>,
    /// The register model's dock answers the cable. This radio can host the other half.
    pub(in crate::board::tests) docked: bool,
    pub(super) rows: [u8; 5],
    pub(super) cable: Option<Vec<u8>>,
    pub(super) sent: Option<Vec<u8>>,
    pub(super) key_ack: KeyAck,
    pub(super) syncs: usize,
    lose_sync: bool,
    pub(super) version_reply: VersionReply,
    pub(super) versions: usize,
    pub(super) paused: bool,
    pub(super) drop_keys: Option<[u8; 5]>,
    pub(super) key_bytes: usize,
    pub(super) statuses: Vec<(u8, u8)>,
    pub(super) drop_idle: bool,
    pub(super) drop_levels: usize,
    pub(super) level_requests: Vec<u32>,
    pub(super) rx_bytes: usize,
    pub(super) transfers: usize,
    pub(super) key_writes: Vec<[u8; 5]>,
    pub(super) opens: usize,
    pub(super) disables: usize,
    pub(super) running_at_boot: bool,
    pub(super) refuse_disable: bool,
    pub(super) busy_roles: u8,
    /// Only a reset frees the old role.
    pub(super) stuck: bool,
    pub(super) resets: usize,
    /// The remote pipe is down or full.
    pub(super) refuse_writes: bool,
    pub(super) remote_writes: usize,
    pub(super) lose_restart: bool,
    pub(super) booting: Option<u32>,
    pub(super) probes: usize,
    pub(super) drop_probes: usize,
    pub(super) silent_startup: bool,
    pub(super) identity: [u8; 6],
    pub(super) identity_reads: usize,
    pub(super) expected_address: [u8; 4],
    pub(super) voltage: Option<u16>,
    pub(super) voltage_delay: u32,
    pub(super) charge: u8,
    pub(super) bad_header: bool,
    pub(super) lose_replies: usize,
    later: Vec<(u32, u16, Vec<u8>)>,
    pub(super) restart_on_voltage: Option<u16>,
    pub(super) headers: Vec<[u8; 2]>,
    pub(super) attempts: usize,
    pub(super) fault: Option<Fault>,
    in_flight: Option<Vec<u8>>,
    blocked: Option<Vec<u8>>,
    delay: u32,
    fragment: usize,
    pipe: u8,
    opened: bool,
    offline: bool,
    phase: Phase,
    upstream: VecDeque<Vec<u8>>,
    downstream: VecDeque<u8>,
    responses: VecDeque<u8>,
    cut_reply: Option<usize>,
    ready_at: u32,
}

/// The stock loader listens for about 300 ms before it starts the application.
const REBOOT_US: u32 = 320_000;

impl Bus {
    pub(super) fn new(pipe: u8, delay: u32, fragment: usize) -> Self {
        Self {
            pipe,
            identity: *b"ABCDEF",
            expected_address: 0x12345678u32.to_le_bytes(),
            delay,
            fragment,
            ..Self::default()
        }
    }

    pub(in crate::board::tests) fn columns(&self, pins: u32) -> u32 {
        let mut cols = 255;
        for (row, bits) in self.rows.iter().enumerate() {
            if pins & (1 << (8 + row)) == 0 {
                cols &= !bits;
            }
        }
        u32::from(cols)
    }

    pub(super) fn queue(&mut self, now: u32, irq: &mut Interrupts, command: u16, payload: &[u8]) {
        if self.responses.is_empty() {
            self.ready_at = now.wrapping_add(self.delay);
            irq.pulse = Some(self.ready_at);
        }
        let mut buf = [0; MAX_FRAME];
        let bytes = Frame { command, payload }.encode(&mut buf).unwrap();
        self.responses.extend(bytes);
        assert!(self.responses.len() <= 256);
    }

    pub(super) fn corrupt(&mut self, now: u32, irq: &mut Interrupts) {
        self.queue(now, irq, 0x4055, &[]);
        *self.responses.back_mut().unwrap() ^= 1;
    }

    pub(super) fn set_offline(&mut self, offline: bool, now: u32, irq: &mut Interrupts) {
        if self.offline == offline {
            return;
        }
        assert!(self.opened);
        self.offline = offline;
        self.upstream.clear();
        self.blocked = None;
        self.downstream.clear();
        self.queue(
            now,
            irq,
            if offline { 0x4013 } else { 0x4012 },
            &[self.pipe],
        );
    }

    pub(super) fn late(&mut self, now: u32, irq: &mut Interrupts) {
        while let Some(i) = (self.later.iter()).position(|(at, ..)| now.wrapping_sub(*at) < 1 << 31)
        {
            let (_, command, payload) = self.later.remove(i);
            self.queue(now, irq, command, &payload);
        }
    }

    pub(super) fn gateway(&mut self, pair: &mut Pair, side: Side, now: u32, irq: &mut Interrupts) {
        self.late(now, irq);
        if let Some(bytes) = self.in_flight.take() {
            let (rx, _) = pair
                .pipe(side)
                .gateway([&bytes, &[]], MAX_RF_SIZE + 1, 0, |_| panic!())
                .unwrap();
            assert_eq!(rx.consumed(), bytes.len());
        }
        if !self.opened || self.paused {
            return;
        }
        let pipe = pair.pipe(side);
        pipe.set_online(!self.offline);
        if self.offline {
            return;
        }
        let retry = self.blocked.is_some();
        let mut data = self
            .blocked
            .take()
            .or_else(|| self.upstream.pop_front())
            .unwrap_or_default();
        if let Ok((packet, _)) = dygma_protocol::Packet::from_rf(&data)
            && !retry
            && packet.command == 1
        {
            self.probes += 1;
            if self.drop_probes > 0 {
                self.drop_probes -= 1;
                data.clear();
            }
        }
        if let Ok((packet, _)) = dygma_protocol::Packet::from_rf(&data)
            && !retry
            && packet.command == dygma_protocol::HAS_KEYS
        {
            let rows = dygma_protocol::rf::KeyReport::decode(packet.payload)
                .unwrap()
                .rows;
            self.key_bytes += data.len();
            self.key_writes.push(rows);
            if self.drop_keys.take_if(|wanted| *wanted == rows).is_some() {
                data.clear();
            }
        }
        if !retry
            && let Ok((packet, _)) = dygma_protocol::Packet::from_rf(&data)
            && matches!(packet.command, 41 | dygma_protocol::rf::IDLE_STATUS)
        {
            assert_eq!(data.len(), 7);
            self.statuses.push((packet.command, packet.payload[0]));
            if packet.command == dygma_protocol::rf::IDLE_STATUS
                && core::mem::take(&mut self.drop_idle)
            {
                data.clear();
            }
        }
        if !retry
            && self.drop_levels > 0
            && let Ok((packet, _)) = dygma_protocol::Packet::from_rf(&data)
            && packet.command == 40
        {
            self.drop_levels -= 1;
            data.clear();
        }
        let empty = self.downstream.is_empty();
        let free = (256 - self.downstream.len()).min(MAX_RF_SIZE);
        let (rx, _) = pipe
            .gateway([&data, &[]], MAX_RF_SIZE + 1, free, |bytes| {
                if let Ok((packet, _)) = dygma_protocol::Packet::from_rf(bytes)
                    && packet.command == 40
                {
                    assert!(packet.payload.is_empty());
                    self.level_requests.push(now);
                }
                self.rx_bytes += bytes.len();
                self.downstream.extend(bytes);
            })
            .unwrap();
        if rx == dygma_protocol::rf::Receive::Blocked {
            self.blocked = Some(data);
        } else {
            assert_eq!(rx.consumed(), data.len());
        }
        if empty && !self.downstream.is_empty() {
            self.queue(now, irq, 0x4011, &[self.pipe]);
        }
    }

    #[cfg(feature = "timed-replay")]
    pub(super) fn flush(
        &mut self,
        pipe: &mut dygma_neuron_wireless::connection::rf::Pipe,
        now: u32,
        irq: &mut Interrupts,
    ) {
        let empty = self.downstream.is_empty();
        let free = (256 - self.downstream.len()).min(MAX_RF_SIZE);
        pipe.gateway([&[], &[]], 0, free, |bytes| {
            self.rx_bytes += bytes.len();
            self.downstream.extend(bytes);
        })
        .unwrap();
        if empty && !self.downstream.is_empty() {
            self.queue(now, irq, 0x4011, &[self.pipe]);
        }
    }

    pub(super) fn read_drained(&self) -> bool {
        self.cut_reply.is_none()
            && self.downstream.is_empty()
            && self.responses.is_empty()
            && matches!(self.phase, Phase::Status)
    }

    pub(super) fn lose_read_and_sync(&mut self, now: u32, irq: &mut Interrupts) {
        assert!(self.read_drained());
        self.lose_sync = true;
        self.queue(now, irq, 0x4011, &[self.pipe]);
    }

    pub(super) fn interrupt_read(&mut self, now: u32, irq: &mut Interrupts, cut: usize) {
        assert!(self.read_drained() && (1..MAX_FRAME).contains(&cut));
        let mut buf = [0; MAX_RF_SIZE];
        let mode = dygma_protocol::Packet {
            command: 21,
            device: dygma_protocol::rf::NEURON,
            more: false,
            payload: &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 1, 0],
        }
        .write_rf(&mut buf)
        .unwrap();
        for _ in 0..4 {
            self.downstream.extend(mode);
        }
        self.cut_reply = Some(cut);
        self.queue(now, irq, 0x4011, &[self.pipe]);
    }

    pub(super) fn partial_strip(&mut self, now: u32, irq: &mut Interrupts, cut: usize) {
        let mut payload = [0x22; 28];
        payload[0] = 0;
        let mut buf = [0; MAX_RF_SIZE];
        let packet = dygma_protocol::Packet {
            command: 25,
            device: dygma_protocol::rf::NEURON,
            more: false,
            payload: &payload,
        }
        .write_rf(&mut buf)
        .unwrap();
        assert!(self.read_drained() && (1..packet.len()).contains(&cut));
        self.downstream.extend(&packet[..cut]);
        self.queue(now, irq, 0x4011, &[self.pipe]);
    }

    pub(super) fn restart(&mut self, now: u32, irq: &mut Interrupts) {
        assert!(
            self.opened
                || self.silent_startup
                || self.identity_reads > 0 && self.identity == [0; 6]
        );
        self.silent_startup = false;
        self.opened = false;
        self.responses.clear();
        self.later.clear();
        self.upstream.clear();
        self.blocked = None;
        self.downstream.clear();
        self.key_ack = KeyAck::Normal;
        self.queue(now, irq, 0x4001, &[]);
    }

    pub(super) fn release_ack(&mut self, now: u32, irq: &mut Interrupts) {
        assert_eq!(self.key_ack, KeyAck::Pending);
        self.key_ack = KeyAck::Normal;
        self.queue(now, irq, 0x8002, &[0, 0]);
    }

    fn command(&mut self, now: u32, irq: &mut Interrupts, bytes: &[u8]) {
        let (frame, rest) = Frame::parse(bytes).unwrap();
        assert!(rest.is_empty());
        if self.lose_replies != 0 {
            self.lose_replies -= 1;
            return;
        }
        let ack = |bus: &mut Self, irq: &mut Interrupts| bus.queue(now, irq, 0x8002, &[0, 0]);
        match (frame.command, frame.payload) {
            (3, []) => {
                assert!(self.docked);
                self.resets += 1;
                self.stuck = false;
                self.opened = false;
                self.running_at_boot = false;
                self.responses.clear();
                self.later.clear();
                self.upstream.clear();
                self.downstream.clear();
                self.blocked = None;
                self.booting = Some(now.wrapping_add(REBOOT_US));
                if !self.lose_restart {
                    self.later
                        .push((now.wrapping_add(REBOOT_US), 0x4001, Vec::new()));
                }
            }
            (0x12, []) | (0x13, _) if self.stuck => {
                let low = if frame.command == 0x12 { 2 } else { 4 };
                self.queue(now, irq, 0x8002, &[low, 1]);
            }
            (1, []) if !self.opened && self.silent_startup => (),
            (1, []) if self.lose_sync => self.syncs += 1,
            (4, []) if self.lose_sync => {
                self.identity_reads += 1;
                self.lose_sync = false;
            }
            (1, []) => {
                if self.opened {
                    self.syncs += 1;
                    if self.key_ack == KeyAck::Pending {
                        self.release_ack(now, irq);
                    }
                }
                self.queue(now, irq, 0x8001, &[1]);
            }
            (4, []) => {
                self.identity_reads += 1;
                let identity = self.identity;
                self.queue(now, irq, 0x8004, &identity);
            }
            (5, []) => {
                self.versions += 1;
                match core::mem::take(&mut self.version_reply) {
                    VersionReply::Silent => (),
                    VersionReply::Backlog { free, stale_status } => {
                        let read = if self.pipe == 1 { 0x801f } else { 0x8211 };
                        for _ in 0..3 {
                            self.queue(now, irq, read, &[0; 64]);
                        }
                        let payload = 32 - free - if stale_status { 9 } else { 0 };
                        self.queue(now, irq, read, &[0; 32][..payload]);
                        if stale_status {
                            self.queue(now, irq, 0x8001, &[1]);
                        }
                        assert_eq!(self.responses.len(), 256 - free);
                        if free >= 10 {
                            self.queue(now, irq, 0x8002, &[1, 0]);
                        }
                    }
                    VersionReply::Full => self.queue(now, irq, 0x8002, &[1, 0]),
                    VersionReply::Delayed => {
                        self.queue(now.wrapping_add(4000), irq, 0x8005, &[0; 8])
                    }
                    VersionReply::Normal => self.queue(now, irq, 0x8005, &[0; 8]),
                }
            }
            (0x13, [2]) if self.running_at_boot || self.opened => {
                self.queue(now, irq, 0x8002, &[4, 1]);
            }
            (0x12, []) => {
                assert!(self.opened || self.running_at_boot || self.docked);
                self.disables += 1;
                if self.refuse_disable {
                    self.queue(now, irq, 0x8002, &[2, 1]);
                    return;
                }
                self.running_at_boot = false;
                self.opened = false;
                self.upstream.clear();
                self.downstream.clear();
                self.blocked = None;
                ack(self, irq);
            }
            (0x13, [2]) if self.disables != 0 && self.busy_roles != 0 => {
                self.busy_roles -= 1;
                self.queue(now, irq, 0x8002, &[4, 1]);
            }
            (0x219, address) => {
                if self.disables != 0 {
                    assert_eq!(self.busy_roles, 0);
                }
                assert!(!self.opened);
                assert_eq!(address, self.expected_address);
                ack(self, irq);
            }
            (0x13, [1]) if self.docked => ack(self, irq),
            (0x13, [2]) | (0x217, [8]) | (0x11, []) => ack(self, irq),
            (0x15, [pipe]) if self.docked && *pipe != self.pipe => {
                self.opened = true;
                self.opens += 1;
                ack(self, irq);
            }
            (0x15, [pipe]) => {
                assert_eq!(*pipe, self.pipe);
                self.opened = true;
                self.opens += 1;
                ack(self, irq);
                self.queue(now, irq, 0x4012, &[self.pipe]);
            }
            (0x25, []) => self.queue(now, irq, 0x8025, &[2]),
            (0x22, []) => self.queue(now, irq, 0x8022, &[self.charge]),
            (0x21, []) if self.restart_on_voltage.is_some() => {
                self.voltage = self.restart_on_voltage.take();
                self.restart(now, irq);
            }
            (0x21, []) if self.voltage_delay != 0 => self.later.push((
                now.wrapping_add(self.voltage_delay),
                0x8021,
                self.voltage.unwrap_or(3900).to_le_bytes().to_vec(),
            )),
            (0x21, []) => self.queue(
                now,
                irq,
                0x8021,
                &self.voltage.unwrap_or(3900).to_le_bytes(),
            ),
            (0x17 | 0x18, _) if self.docked => {
                self.remote_writes += 1;
                let low = if self.refuse_writes { 7 } else { 0 };
                self.queue(now, irq, 0x8002, &[low, u8::from(low != 0)]);
            }
            (cmd @ (0x17 | 0x18), data) => {
                assert_eq!(cmd, 0x16 + u16::from(self.pipe));
                self.upstream.push_back(data.to_vec());
                if dygma_protocol::Packet::from_rf(data).unwrap().0.command
                    == dygma_protocol::HAS_KEYS
                {
                    match self.key_ack {
                        KeyAck::DelayNext => {
                            self.key_ack = KeyAck::Pending;
                            return;
                        }
                        KeyAck::Truncate(keep) => {
                            self.key_ack = KeyAck::Normal;
                            let start = self.responses.len();
                            ack(self, irq);
                            assert!((1..self.responses.len() - start).contains(&keep));
                            self.responses.truncate(start + keep);
                            return;
                        }
                        KeyAck::DropNext => {
                            self.key_ack = KeyAck::Normal;
                            return;
                        }
                        KeyAck::Pending => self.release_ack(now, irq),
                        KeyAck::Normal => (),
                    }
                }
                ack(self, irq);
            }
            (0x1f | 0x211, []) if self.lose_sync => self.queue(now, irq, 0x8002, &[8, 1]),
            (cmd @ (0x1f | 0x211), []) if self.docked => self.queue(now, irq, cmd | 0x8000, &[]),
            (cmd @ (0x1f | 0x211), []) => {
                assert_eq!(cmd, if self.pipe == 1 { 0x1f } else { 0x211 });
                let n = self.downstream.len().min(MAX_FRAME - 8);
                let bytes: Vec<_> = self.downstream.drain(..n).collect();
                self.queue(now, irq, cmd | 0x8000, &bytes);
                if let Some(cut) = self.cut_reply.take() {
                    assert_eq!(self.responses.len(), MAX_FRAME);
                    self.responses.truncate(cut);
                }
                if !self.downstream.is_empty() {
                    self.queue(now, irq, 0x4011, &[self.pipe]);
                }
            }
            _ => panic!("unexpected command {frame:?}"),
        }
    }

    pub(in crate::board::tests) fn select(&mut self, pin: u8, now: u32) -> Vec<u8> {
        match pin {
            NEURON => {
                self.attempts += 1;
                if let Some(header) = self.headers.pop() {
                    return header.to_vec();
                }
                return self.cable.take().expect("wired request on RF");
            }
            LED => return Vec::new(),
            18 => (),
            _ => panic!("unexpected chip select"),
        }
        if self
            .booting
            .is_some_and(|end| now.wrapping_sub(end) >= 1 << 31)
        {
            self.phase = Phase::Status;
            return vec![255; 2];
        }
        self.booting = None;
        if core::mem::take(&mut self.bad_header) {
            return vec![2, 0];
        }
        let status = match self.phase {
            Phase::Status
                if !self.responses.is_empty() && now.wrapping_sub(self.ready_at) < 1 << 31 =>
            {
                0x85
            }
            Phase::Status => 0x82,
            Phase::Grant | Phase::Write => 0x80,
            Phase::Confirm => 0x83,
            Phase::Read => {
                let n = self.fragment.min(self.responses.len());
                assert!((1..=MAX_FRAME).contains(&n));
                let mut bytes = vec![n as u8 + 2, 3];
                bytes.extend(self.responses.drain(..n));
                return bytes;
            }
        };
        vec![2, status]
    }

    pub(in crate::board::tests) fn release(
        &mut self,
        pin: u8,
        now: u32,
        tx: &[u8],
        irq: &mut Interrupts,
    ) {
        if pin == NEURON {
            assert!(self.sent.replace(tx.to_vec()).is_none());
            return;
        }
        self.transfers += 1;
        if self.booting.is_some() {
            return;
        }
        self.phase = match (&self.phase, tx) {
            (Phase::Status | Phase::Confirm, [255, 255]) => Phase::Status,
            (Phase::Status, [2, 1]) => Phase::Grant,
            (Phase::Grant, [255, 255]) => Phase::Write,
            (Phase::Write, [n, 3, frame @ ..]) if usize::from(*n) == tx.len() => {
                self.command(now, irq, frame);
                Phase::Confirm
            }
            (Phase::Status, [2, 2]) => Phase::Read,
            (Phase::Read, bytes) if bytes.iter().all(|&b| b == 255) => {
                if !self.responses.is_empty() {
                    self.ready_at = now.wrapping_add(self.delay);
                    irq.pulse = Some(self.ready_at);
                }
                Phase::Status
            }
            _ => panic!("unexpected SPI transfer {tx:?}"),
        };
        match self.fault {
            Some(Fault::SkipGrant) if self.phase == Phase::Grant => (),
            Some(Fault::Restart(phase) | Fault::ForwardAndRestart(phase))
                if self.phase == phase =>
            {
                if matches!(self.fault, Some(Fault::ForwardAndRestart(_))) {
                    self.in_flight = Some(self.upstream.pop_front().unwrap());
                }
                self.restart(now, irq);
            }
            _ => return,
        }
        self.fault = None;
        self.phase = Phase::Status;
    }
}
