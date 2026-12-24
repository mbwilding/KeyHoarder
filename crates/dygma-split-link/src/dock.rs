//! One physical SPI link with independent left and right Bluetooth relay peers.
use crate::{
    delivery::Display,
    wired::{Port, Wired},
};
use dygma_protocol::{Error, Packet, ROWS, SLOT_SIZE, Side, spi::Link};

const PORTS: [Port; 2] = [Port::One, Port::Two];
const NEURON: u8 = 8;
const LEFT: u8 = 9;
const RIGHT: u8 = 10;

#[derive(Default)]
pub struct Dock {
    link: Link,
    peers: Wired,
    next: usize,
    probe: Option<u32>,
    keys: [DockKeys; 2],
}

#[derive(Default)]
struct DockKeys {
    last: Option<u32>,
    down: [u8; ROWS],
    blocked: [u8; ROWS],
}

impl DockKeys {
    fn release(&mut self) {
        self.last = None;
        self.blocked = self.down;
    }

    fn update(&mut self, now: u32, mut rows: [u8; ROWS]) -> [u8; ROWS] {
        self.down = rows;
        self.last = (rows != [0; ROWS]).then_some(now);
        for (row, blocked) in rows.iter_mut().zip(&mut self.blocked) {
            *blocked &= *row;
            *row &= !*blocked;
        }
        rows
    }
}

impl Dock {
    pub fn matrix(&self) -> &crate::Matrix {
        self.peers.matrix()
    }

    pub fn telemetry(&self) -> crate::wired::Telemetry {
        let mut telemetry = self.peers.telemetry();
        for (info, device) in [(&mut telemetry.left, LEFT), (&mut telemetry.right, RIGHT)] {
            info.wireless_device = info.connected.then_some(device);
        }
        telemetry
    }

    pub fn configure(&mut self, interval: Option<u8>, saving: Option<u8>) {
        if let Some(value) = interval {
            self.peers.set_keyscan_interval(value);
        }
        if let Some(value) = saving {
            self.peers.set_battery_saving(value);
        }
    }

    pub fn rearm(&self) -> dygma_protocol::spi::Rearm {
        self.link.rearm()
    }

    pub fn response(&self) -> &[u8] {
        self.link.response()
    }

    pub fn tick(&mut self, now: u32) {
        let expired = self.peers.tick(now);
        for (i, port) in PORTS.into_iter().enumerate() {
            if expired[i] {
                self.keys[i].release();
            } else if !self.peers.selecting_host()
                && self.keys[i].last.is_some_and(|last| {
                    now.wrapping_sub(last) >= dygma_protocol::FAST_DISCONNECT_MS
                })
            {
                self.keys[i].release();
                self.peers.expire_keys(port);
            }
        }
        if self
            .probe
            .is_some_and(|sent| now.wrapping_sub(sent) >= Wired::RELAY_PROBE_MS)
        {
            self.probe = None;
        }
    }

    pub fn columns(&self) -> u16 {
        self.peers.reported_columns()
    }

    pub fn advertise(&mut self, lights: Option<crate::half_lighting::PairingLights>) {
        self.peers.advertise_bluetooth(lights);
    }

    pub fn transfer(&mut self, now: u32, rx: &[u8], display: &mut Display) {
        self.tick(now);
        if rx == [0xff, 0xff] {
            for port in PORTS {
                if self.peers.connected(port).is_some() {
                    if let Some(last) = &mut self.keys[port.index()].last {
                        *last = now;
                    }
                    self.peers.activity(port, now);
                }
            }
        }
        self.peers.set_host_connected(true);
        self.peers
            .mark_lighting(core::mem::take(&mut display.dirty), display.sleep.take());
        if self.probe.is_none() && PORTS.iter().all(|&port| self.peers.bound(port).is_none()) {
            self.link.transfer_with(
                rx,
                Some(|| {
                    self.probe = Some(now);
                    Packet {
                        command: 1,
                        device: NEURON,
                        more: false,
                        payload: &[],
                    }
                    .to_spi_slot()
                    .ok()
                }),
            );
            return;
        }
        let ready = PORTS.map(|port| {
            self.peers.peek(port).is_some() || self.peers.has_lighting(port, &display.state)
        });
        let index = if ready[self.next] {
            self.next
        } else {
            1 - self.next
        };
        let port = PORTS[index];
        let build = || {
            let slot = if let Some(packet) = self.peers.pop(port) {
                packet.to_spi_slot().ok()?
            } else {
                self.peers.lighting_slot(port, &display.state, false)?
            };
            let mut packet = Packet::from_spi_slot(&slot).ok()?;
            if packet.command == crate::wired::HOST_CONNECTION {
                packet.payload = &[1, 1, 0, 0];
            }
            packet.device = LEFT + index as u8;
            packet.more |= ready[1 - index] || self.peers.has_lighting(port, &display.state);
            self.next = 1 - index;
            packet.to_spi_slot().ok()
        };
        self.link.transfer_with(rx, ready[index].then_some(build));
    }

    pub fn dispatch(&mut self, now: u32) -> Option<Result<(), Error>> {
        let slot = self.link.pop()?;
        let result = self.receive(now, &slot);
        if result.is_err() {
            self.link.reject_received();
        }
        Some(result)
    }

    fn receive(&mut self, now: u32, slot: &[u8; SLOT_SIZE]) -> Result<(), Error> {
        let mut packet = Packet::from_spi_slot(slot)?;
        let (port, side) = match packet.device {
            LEFT => (Port::One, Side::Left),
            RIGHT => (Port::Two, Side::Right),
            _ => return Err(Error::UnexpectedDevice),
        };
        packet.device -= LEFT - 1;
        let filtered;
        if packet.command == dygma_protocol::HAS_KEYS {
            let (_, rows) = packet.key_state()?;
            if self.peers.connected(port) == Some(side) {
                filtered = self.keys[port.index()].update(now, rows);
                packet.payload = &filtered;
            }
        }
        if packet.command == 2 && packet.payload.is_empty() {
            let other = PORTS[1 - port.index()];
            if self.probe.is_some() || self.peers.connected(other).is_some() {
                self.peers
                    .relay_response(port, side, self.probe.unwrap_or(now));
            }
        }
        self.peers.receive(port, now, packet)?;
        if self.peers.connected(port).is_none() {
            self.keys[port.index()].release();
        }
        Ok(())
    }
}
