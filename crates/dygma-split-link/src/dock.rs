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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Selector {
    #[default]
    Hidden,
    Choosing,
    Connecting,
}

#[derive(Default)]
pub struct Dock {
    link: Link,
    peers: Wired,
    selector: Selector,
    next: usize,
    probe: Option<u32>,
    menu_refresh: [Option<u32>; 2],
    keys: [DockKeys; 2],
    counters: [Counters; 2],
}

#[derive(Default)]
struct DockKeys {
    down: [u8; ROWS],
    blocked: [u8; ROWS],
}

impl DockKeys {
    fn release(&mut self) {
        self.blocked = self.down;
    }

    fn update(&mut self, mut rows: [u8; ROWS]) -> [u8; ROWS] {
        self.down = rows;
        for (row, blocked) in rows.iter_mut().zip(&mut self.blocked) {
            *blocked &= *row;
            *row &= !*blocked;
        }
        rows
    }
}

#[derive(Default, Copy, Clone)]
struct Counters {
    joins: u8,
    requests: u8,
    status: u8,
    menu: u8,
    normal: u8,
}

fn count(value: &mut u8) {
    *value = value.saturating_add(1);
}

impl Dock {
    pub fn counters(&self) -> [[u8; 5]; 2] {
        self.counters
            .map(|c| [c.joins, c.requests, c.status, c.menu, c.normal])
    }

    pub fn matrix(&self) -> &crate::Matrix {
        self.peers.matrix()
    }

    pub fn telemetry(&self) -> crate::wired::Telemetry {
        let mut telemetry = self.peers.telemetry();
        for (port, info, device) in [
            (Port::One, &mut telemetry.left, LEFT),
            (Port::Two, &mut telemetry.right, RIGHT),
        ] {
            if self.peers.connected(port).is_some() {
                info.wireless_device = Some(device);
            } else {
                *info = Default::default();
            }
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
        for (keys, expired) in self.keys.iter_mut().zip(self.peers.tick(now)) {
            if expired {
                keys.release();
            }
        }
        if self
            .probe
            .is_some_and(|sent| now.wrapping_sub(sent) >= crate::wired::DISCONNECT_MS)
        {
            self.probe = None;
        }
    }

    pub fn columns(&self) -> u16 {
        self.peers.reported_columns()
    }

    pub fn set_selector(&mut self, visible: Selector) {
        if self.selector != visible {
            self.selector = visible;
            self.peers.refresh_modes();
        }
    }

    pub fn advertise(&mut self, now: u32, lights: Option<crate::half_lighting::PairingLights>) {
        let changed = self.peers.advertise_bluetooth(lights);
        for port in PORTS {
            let retry = &mut self.menu_refresh[port.index()];
            if changed {
                *retry = lights.map(|_| now);
                self.peers.refresh_dock_host(port);
            } else if retry.is_some_and(|start| now.wrapping_sub(start) >= 300) {
                *retry = None;
                self.peers.refresh_dock_host(port);
            }
        }
    }

    pub fn transfer(&mut self, now: u32, rx: &[u8], display: &mut Display) {
        self.tick(now);
        if self.probe.is_some() || PORTS.iter().any(|&port| self.peers.bound(port).is_some()) {
            self.link.keep_unread(rx);
        } else {
            // An unread slot for a half that left would confuse the next one to dock.
            self.link.replace_tx(None);
        }
        if rx == [0xff, 0xff] {
            for port in PORTS {
                if self.peers.connected(port).is_some() {
                    self.peers.activity(port, now);
                }
            }
        }
        self.peers.set_host_connected(true);
        self.peers
            .mark_lighting(core::mem::take(&mut display.dirty), display.sleep.take());
        if self
            .probe
            .is_none_or(|sent| now.wrapping_sub(sent) >= Wired::RELAY_PROBE_MS)
            && PORTS.iter().all(|&port| self.peers.bound(port).is_none())
        {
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
                const SOLID_BLUE: u8 = 6;
                const SOLID_GREEN: u8 = 5;
                let mode = display.state.mode;
                if display.state.active() {
                    display.state.mode = match self.selector {
                        Selector::Hidden => mode,
                        Selector::Choosing => SOLID_BLUE,
                        Selector::Connecting => SOLID_GREEN,
                    };
                }
                let slot = self.peers.lighting_slot(port, &display.state, false);
                display.state.mode = mode;
                slot?
            };
            let mut packet = Packet::from_spi_slot(&slot).ok()?;
            let counters = &mut self.counters[index];
            if packet.command == 21 {
                if self.peers.showing_menu() || self.selector != Selector::Hidden {
                    count(&mut counters.menu);
                } else {
                    count(&mut counters.normal);
                }
            }
            if packet.command == crate::wired::HOST_CONNECTION {
                count(&mut counters.status);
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
                filtered = self.keys[port.index()].update(rows);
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
        let was_connected = self.peers.connected(port).is_some();
        self.peers.receive(port, now, packet)?;
        let counters = &mut self.counters[port.index()];
        if was_connected && matches!(packet.command, 21 | 53) {
            count(&mut counters.requests);
        }
        if self.peers.connected(port).is_none() {
            self.menu_refresh[port.index()] = None;
            self.keys[port.index()].release();
        } else if !was_connected {
            count(&mut counters.joins);
            self.probe = None;
            self.menu_refresh[port.index()] = self.peers.showing_menu().then_some(now);
        }
        Ok(())
    }
}
