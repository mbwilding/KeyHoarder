use crate::Events;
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
const INPUT_BUDGET: usize = 32;

pub(crate) enum Reboot {
    Disabled,
    #[cfg(not(target_os = "none"))]
    Replay,
    #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
    N2(crate::bootloader::N2<embassy_nrf::nvmc::Nvmc<'static>>),
}

impl Reboot {
    async fn request(&mut self) {
        #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
        if let Self::N2(loader) = self {
            use embassy_nrf::pac;
            embassy_time::Timer::after_millis(100).await;
            let status = pac::POWER.usbregstatus().read();
            if status.vbusdetect()
                && status.outputrdy()
                && pac::POWER.events_usbremoved().read() == 0
                && pac::POWER.events_pofwarn().read() == 0
                && pac::USBD.events_usbreset().read() == 0
                && !pac::WDT.runstatus().read().runstatus()
                && loader.request()
            {
                cortex_m::peripheral::SCB::sys_reset();
            }
            *self = Self::Disabled;
        }
    }
}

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

pub(crate) fn apply_settings(focus: &mut Focus, events: &Events, starting: bool) {
    let mut keyboard = events.keyboard.borrow_mut();
    if starting {
        #[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
        events.rf.load(focus);
        let previous = keyboard.top_layer();
        focus.apply_keyboard(&mut keyboard);
        if keyboard.top_layer() != previous {
            events.lens.resync(keyboard.top_layer());
        }
    } else {
        focus.apply_keyboard_with(&mut keyboard, |out| events.output(out));
    }
    let mut display = events.change_display();
    focus.apply_lighting(&mut display);
    display.set_layer(keyboard.top_layer());
}

impl<'d, D: Driver<'d>> Cdc<'d, D> {
    async fn reply(
        &mut self,
        #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
        mut reply: defy_core::focus::Response<'_>,
        #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
        reply: &mut defy_core::focus::Response<'_>,
    ) -> Result<(), EndpointError> {
        loop {
            let packet = reply.next_packet(PACKET_SIZE as usize);
            self.tx.write(packet).await?;
            if packet.len() < PACKET_SIZE as usize {
                return Ok(());
            }
            yield_now().await;
        }
    }

    pub async fn run(
        &mut self,
        #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
        replay: &mut dyn crate::FocusReplay,
        #[cfg(all(target_os = "none", not(feature = "settings-replay")))] focus: &mut Focus,
        events: &Events,
        reboot: &mut Reboot,
    ) -> Result<(), EndpointError> {
        #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
        let (focus, poll) = replay.split();
        focus.reset_line();
        #[cfg(all(feature = "key-confirm", target_arch = "arm"))]
        events.boot_key.cancel();
        #[cfg(all(feature = "spi-diagnostics", target_arch = "arm"))]
        focus.set_spi_sampler(crate::diagnostics::live);
        while focus.remap_step() {
            yield_now().await;
        }
        apply_settings(focus, events, true);
        if let Some(value) = focus.take_keyscan_interval() {
            events.keyscan.set(Some(value));
        }
        focus.set_bootloader_available(!matches!(reboot, Reboot::Disabled));
        let mut buf = [0; PACKET_SIZE as usize];
        loop {
            #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
            let n =
                crate::poll_during(poll, &mut crate::Input::Live(focus), self.rx.read(&mut buf))
                    .await?;
            #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
            let n = self.rx.read(&mut buf).await?;
            for (part, chunk) in buf[..n].chunks(INPUT_BUDGET).enumerate() {
                if part != 0 {
                    yield_now().await;
                }
                for (i, &byte) in chunk.iter().enumerate() {
                    let bulk = byte == b'\n' && focus.has_bulk_arguments();
                    if byte == b'\n' {
                        if i != 0 && bulk {
                            yield_now().await;
                        }
                        focus.set_telemetry(events.telemetry.get());
                        focus.sync_display(&mut events.change_display());
                        focus.update_keyboard(&events.keyboard.borrow());
                    }
                    #[cfg(all(feature = "key-confirm", target_arch = "arm"))]
                    let reply = focus.push_keyed(byte, &events.boot_key, || {
                        embassy_time::Instant::now().as_millis()
                    });
                    #[cfg(not(all(feature = "key-confirm", target_arch = "arm")))]
                    let reply = focus.push_stream(byte);
                    if let Some(reply) = reply {
                        #[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
                        if let Some(event) = &reply.side_event {
                            events.rf.record(event, &mut events.inputs.borrow_mut());
                        }
                        #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
                        let (mut reply, mut read) = reply.split_read();
                        if bulk || reply.has_table_values() {
                            yield_now().await;
                        }
                        let result = if let Some(ack) = reply.acknowledgement() {
                            {
                                let mut keyboard = events.keyboard.borrow_mut();
                                if focus.apply_macro_map(&mut keyboard, |out| events.output(out)) {
                                    events.change_display().set_layer(keyboard.top_layer());
                                }
                            }
                            #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
                            let result = self.tx.write(ack).await;
                            #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
                            let result = crate::poll_during(
                                poll,
                                &mut crate::Input::Live(focus),
                                self.tx.write(ack),
                            )
                            .await;
                            result
                        } else {
                            #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
                            let result = self.reply(reply).await;
                            #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
                            let result = match read.as_mut() {
                                Some(read) => {
                                    crate::poll_during(poll, read, self.reply(&mut reply)).await
                                }
                                None => self.reply(&mut reply).await,
                            };
                            result
                        };
                        if let Some(value) = focus.take_keyscan_interval() {
                            events.keyscan.set(Some(value));
                        }
                        let requested = focus.take_bootloader_request();
                        result?;
                        while focus.remap_step() {
                            yield_now().await;
                        }
                        apply_settings(focus, events, false);
                        #[cfg(all(feature = "first-save", target_arch = "arm"))]
                        if focus.save_state == defy_core::focus::image::SaveState::Pending {
                            focus.save_state = crate::first_save::save(focus, reboot).await;
                        }
                        if requested {
                            #[cfg(not(target_os = "none"))]
                            if matches!(reboot, Reboot::Replay) {
                                yield_now().await;
                                crate::poll_during(
                                    poll,
                                    &mut crate::Input::Reboot(focus),
                                    core::future::pending::<()>(),
                                )
                                .await;
                            }
                            reboot.request().await;
                            focus.set_bootloader_available(false);
                        }
                        if i + 1 < chunk.len() {
                            yield_now().await;
                        }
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
