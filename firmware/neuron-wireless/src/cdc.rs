use defy_core::focus::Focus;
use embassy_futures::yield_now;
use embassy_usb::{
    Builder, Handler,
    control::{InResponse, OutResponse, Recipient, Request, RequestType},
    driver::{Driver, EndpointError, EndpointIn, EndpointOut},
    types::StringIndex,
};

const SET_LINE_CODING: u8 = 0x20;
const GET_LINE_CODING: u8 = 0x21;
const SET_CONTROL_LINE_STATE: u8 = 0x22;
const DEFAULT_CODING: [u8; 7] = [0x00, 0xc2, 0x01, 0, 0, 0, 8];
const PACKET_SIZE: u16 = 64;

pub struct Control {
    interface: u8,
    name: StringIndex,
    coding: [u8; 7],
    lines: u16,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            interface: 0,
            name: StringIndex(4),
            coding: DEFAULT_CODING,
            lines: 0,
        }
    }
}

impl Control {
    fn handles(&self, request: Request) -> bool {
        request.request_type == RequestType::Class
            && request.recipient == Recipient::Interface
            && request.index == u16::from(self.interface)
    }
}

impl Handler for Control {
    fn reset(&mut self) {
        self.coding = DEFAULT_CODING;
        self.lines = 0;
    }

    fn get_string(&mut self, index: StringIndex, _: u16) -> Option<&str> {
        (index == self.name).then_some("TinyUSB Serial")
    }

    fn control_out(&mut self, req: Request, data: &[u8]) -> Option<OutResponse> {
        if !self.handles(req) {
            return None;
        }
        match (req.request, req.length, data.len()) {
            (SET_LINE_CODING, 7, 7) => self.coding.copy_from_slice(data),
            (SET_CONTROL_LINE_STATE, 0, 0) => self.lines = req.value & 3,
            _ => return Some(OutResponse::Rejected),
        }
        Some(OutResponse::Accepted)
    }

    fn control_in<'a>(&'a mut self, req: Request, _: &'a mut [u8]) -> Option<InResponse<'a>> {
        if !self.handles(req) {
            return None;
        }
        Some(match (req.request, req.length) {
            (GET_LINE_CODING, 7) => InResponse::Accepted(&self.coding),
            _ => InResponse::Rejected,
        })
    }
}

pub struct Cdc<'d, D: Driver<'d>> {
    _notifications: D::EndpointIn,
    rx: D::EndpointOut,
    tx: D::EndpointIn,
}

pub fn build<'d, D: Driver<'d>>(
    builder: &mut Builder<'d, D>,
    control: &'d mut Control,
) -> Cdc<'d, D> {
    let mut function = builder.function(2, 2, 0);
    let mut comm = function.interface();
    let number = u8::from(comm.interface_number());
    control.interface = number;
    control.name = comm.string();
    let mut alt = comm.alt_setting(2, 2, 0, Some(control.name));
    alt.descriptor(0x24, &[0, 0x20, 1]);
    alt.descriptor(0x24, &[1, 0, number + 1]);
    alt.descriptor(0x24, &[2, 2]);
    alt.descriptor(0x24, &[6, number, number + 1]);
    let notifications = alt.endpoint_interrupt_in(None, 8, 16);

    let mut data = function.interface();
    let mut alt = data.alt_setting(0x0a, 0, 0, None);
    let rx = alt.endpoint_bulk_out(None, PACKET_SIZE);
    let tx = alt.endpoint_bulk_in(None, PACKET_SIZE);
    drop(function);
    builder.handler(control);
    Cdc {
        _notifications: notifications,
        rx,
        tx,
    }
}

impl<'d, D: Driver<'d>> Cdc<'d, D> {
    pub async fn run(&mut self) -> Result<(), EndpointError> {
        let mut focus = Focus::default();
        let mut buf = [0; PACKET_SIZE as usize];
        loop {
            let n = self.rx.read(&mut buf).await?;
            for (i, &byte) in buf[..n].iter().enumerate() {
                if let Some(reply) = focus.push(byte) {
                    self.tx.write_transfer(reply, true).await?;
                    if i + 1 < n {
                        yield_now().await;
                    }
                }
            }
            yield_now().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embassy_usb::driver::Direction;

    #[test]
    fn coding_and_lines_reset_with_the_bus() {
        let mut control = Control::default();
        let mut req = Request {
            direction: Direction::Out,
            request_type: RequestType::Class,
            recipient: Recipient::Interface,
            request: SET_LINE_CODING,
            value: 0,
            index: 0,
            length: 7,
        };
        let coding = [0xb0, 4, 0, 0, 0, 0, 8];
        assert_eq!(
            control.control_out(req, &coding[..6]),
            Some(OutResponse::Rejected)
        );
        assert_eq!(
            control.control_out(req, &coding),
            Some(OutResponse::Accepted)
        );
        req.direction = Direction::In;
        req.request = GET_LINE_CODING;
        assert_eq!(
            control.control_in(req, &mut []),
            Some(InResponse::Accepted(&coding))
        );
        req.index = 2;
        assert_eq!(control.control_in(req, &mut []), None);
        req.index = 0;
        req.direction = Direction::Out;
        req.request = SET_CONTROL_LINE_STATE;
        req.length = 0;
        req.value = 3;
        assert_eq!(control.control_out(req, &[]), Some(OutResponse::Accepted));
        assert_eq!(control.lines, 3);
        control.reset();
        assert_eq!(control.lines, 0);
        assert_eq!(control.coding, DEFAULT_CODING);
    }
}
