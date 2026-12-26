use super::{interrupt, payload};
use core::{cell::Cell, future::pending, hint::black_box};
use dygma_half_loader::{
    paged::{BUDGET, PAGE_SIZE},
    rescue::{STOP, Side, hello, tag},
};
use dygma_neuron_wireless::recovery::paged::page_tag;
use embassy_usb::driver::*;

include!("../replay-guests/examples/common/usb.rs");

#[derive(Default)]
pub struct Traffic {
    descriptors: Cell<usize>,
    configurations: Cell<usize>,
    pub accepted: Cell<usize>,
    bytes: Cell<usize>,
    pub received: Cell<usize>,
    packet: Cell<usize>,
    offset: Cell<usize>,
    index: usize,
    requested: usize,
    pub selections: Cell<usize>,
    left: bool,
    corrupt: bool,
}

impl Traffic {
    pub fn new(index: usize, left: bool, corrupt: bool, requested: usize) -> Self {
        Self {
            index,
            requested,
            left,
            corrupt,
            configurations: Cell::new(1),
            ..Self::default()
        }
    }
}

impl EndpointIn for Ep<'_> {
    async fn write(&mut self, data: &[u8]) -> Result<(), EndpointError> {
        assert_eq!(self.info.addr.index(), 2);
        interrupt();
        if data.len() == 40 {
            let t = self.traffic;
            let choice = if t.selections.get() == 0 {
                t.requested
            } else {
                t.index
            };
            let side = if t.left { Side::Left } else { Side::Right };
            assert_eq!(data, BUDGET[choice].request(side));
            t.selections.set(t.selections.get() + 1);
        }
        if data.len() == 64 {
            self.traffic
                .received
                .set(self.traffic.received.get() + data.len());
        }
        Ok(())
    }
}

impl EndpointOut for Ep<'_> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, EndpointError> {
        interrupt();
        let t = self.traffic;
        let side = if t.left { Side::Left } else { Side::Right };
        let plan = &BUDGET[t.index];
        let offset = t.offset.get();
        let packet = t.packet.get();
        t.packet.set(packet + 1);
        let mut put = |v: &[u8]| {
            buf[..v.len()].copy_from_slice(v);
            Ok(v.len())
        };
        match packet {
            0 => put(&hello(side)),
            1 => put(&BUDGET[t.requested].request(side)),
            2 => put(&plan.confirm(side)),
            _ if offset == plan.length() => {
                t.offset.set(offset + 1);
                put(&tag(side, *b"ACCEPT-R"))
            }
            _ if offset > plan.length() => put(&tag(side, STOP)),
            _ if offset.is_multiple_of(PAGE_SIZE) && packet == 3 => {
                put(&page_tag(side, (offset / PAGE_SIZE) as u8))
            }
            _ => {
                let n = 41
                    .min(PAGE_SIZE - offset % PAGE_SIZE)
                    .min(plan.length() - offset);
                buf[..n].copy_from_slice(&payload(t.index)[offset..offset + n]);
                if t.corrupt && offset == PAGE_SIZE {
                    buf[0] ^= 1;
                }
                t.offset.set(offset + n);
                if (offset + n).is_multiple_of(PAGE_SIZE) {
                    t.packet.set(3);
                }
                Ok(n)
            }
        }
    }
}
