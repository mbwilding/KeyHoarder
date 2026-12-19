use crate::{Events, Platform};
use embassy_futures::{
    select::{Either3, select3},
    yield_now,
};
use embassy_usb::{
    Builder, Handler,
    control::{InResponse, OutResponse, Recipient, Request, RequestType},
    driver::{Driver, EndpointError, EndpointIn, EndpointOut},
    types::StringIndex,
};
use focus_protocol::Focus;

const SET_LINE_CODING: u8 = 0x20;
const GET_LINE_CODING: u8 = 0x21;
const SET_CONTROL_LINE_STATE: u8 = 0x22;
const DEFAULT_CODING: [u8; 7] = [0x00, 0xc2, 0x01, 0, 0, 0, 8];
const PACKET_SIZE: u16 = 64;
const INPUT_BUDGET: usize = 32;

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
        #[cfg(feature = "rf-replay")]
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
        #[cfg(not(feature = "settings-replay"))] mut reply: focus_protocol::Response<'_>,
        #[cfg(feature = "settings-replay")] reply: &mut focus_protocol::Response<'_>,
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
        #[cfg(feature = "settings-replay")] replay: &mut dyn crate::FocusReplay,
        #[cfg(not(feature = "settings-replay"))] focus: &mut Focus,
        config: &mut crate::config::Config<'d, D>,
        events: &Events,
        platform: &mut impl Platform,
        #[cfg(feature = "host-model")] replay_reboot: bool,
    ) -> Result<(), EndpointError> {
        #[cfg(feature = "settings-replay")]
        let (focus, poll) = replay.split();
        focus.reset_line();
        #[cfg(feature = "key-confirm")]
        events.boot_key.cancel();
        platform.session(focus);
        while focus.remap_step() {
            yield_now().await;
        }
        apply_settings(focus, events, true);
        if let Some(value) = focus.take_keyscan_interval() {
            events.keyscan.set(Some(value));
        }
        #[cfg(feature = "host-model")]
        let loader_available = replay_reboot || platform.loader_available();
        #[cfg(not(feature = "host-model"))]
        let loader_available = platform.loader_available();
        focus.set_bootloader_available(loader_available);
        let mut buf = [0; PACKET_SIZE as usize];
        let mut frame = [0; config_protocol::REPORT];
        loop {
            let wait = select3(
                self.rx.read(&mut buf),
                config.read(&mut frame),
                events.config_wake.wait(),
            );
            #[cfg(feature = "settings-replay")]
            let ready = crate::poll_during(poll, &mut crate::Input::Live(focus), wait).await;
            #[cfg(not(feature = "settings-replay"))]
            let ready = wait.await;
            let n = match ready {
                Either3::First(n) => n?,
                Either3::Second(n) => {
                    let n = n?;
                    config_request(&frame[..n], config, focus, events, platform).await?;
                    continue;
                }
                Either3::Third(()) => {
                    while let Some(event) = events.take_config_event() {
                        config.event(&event).await?;
                    }
                    continue;
                }
            };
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
                    #[cfg(feature = "key-confirm")]
                    let reply = focus.push_keyed(byte, &events.boot_key, || platform.now_ms());
                    #[cfg(not(feature = "key-confirm"))]
                    let reply = focus.push_stream(byte);
                    if let Some(reply) = reply {
                        #[cfg(feature = "rf-replay")]
                        if let Some(event) = &reply.side_event {
                            events.rf.record(event, &mut events.inputs.borrow_mut());
                        }
                        #[cfg(feature = "settings-replay")]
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
                            #[cfg(not(feature = "settings-replay"))]
                            let result = self.tx.write(ack).await;
                            #[cfg(feature = "settings-replay")]
                            let result = crate::poll_during(
                                poll,
                                &mut crate::Input::Live(focus),
                                self.tx.write(ack),
                            )
                            .await;
                            result
                        } else {
                            #[cfg(not(feature = "settings-replay"))]
                            let result = self.reply(reply).await;
                            #[cfg(feature = "settings-replay")]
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
                        #[cfg(feature = "first-save")]
                        if focus.save_state == focus_protocol::image::SaveState::Pending {
                            focus.save_state = platform.save(focus).await;
                        }
                        if requested {
                            #[cfg(feature = "host-model")]
                            if replay_reboot {
                                yield_now().await;
                                crate::poll_during(
                                    poll,
                                    &mut crate::Input::Reboot(focus),
                                    core::future::pending::<()>(),
                                )
                                .await;
                            }
                            platform.enter_loader().await;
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

async fn config_request<'d, D: Driver<'d>>(
    frame: &[u8],
    config: &mut crate::config::Config<'d, D>,
    focus: &mut Focus,
    events: &Events,
    platform: &mut impl Platform,
) -> Result<(), EndpointError> {
    use crate::config::After;
    use config_protocol::{MAX_CHUNK, MAX_MESSAGE, Reason, Request, Response};
    let mut input = [0u8; MAX_MESSAGE];
    let Some((id, len)) = config.accept(frame, &mut input) else {
        return Ok(());
    };
    focus.set_telemetry(events.telemetry.get());
    focus.sync_display(&mut events.change_display());
    focus.update_keyboard(&events.keyboard.borrow());
    let mut scratch = [0u8; MAX_CHUNK];
    let (response, after) = match config_protocol::decode::<Request<'_>>(&input[..len]) {
        Some(request) => crate::config::handle(request, focus, events, platform, &mut scratch),
        None => (Response::Rejected(Reason::Malformed), After::Nothing),
    };
    #[cfg(feature = "rf-replay")]
    if let Some(event) = focus.take_side_event() {
        events.rf.record(&event, &mut events.inputs.borrow_mut());
    }
    if !matches!(after, After::Save) {
        config.respond(id, &response).await?;
    }
    if let Some(value) = focus.take_keyscan_interval() {
        events.keyscan.set(Some(value));
    }
    while focus.remap_step() {
        yield_now().await;
    }
    apply_settings(focus, events, false);
    match after {
        After::Nothing => {}
        After::Save => {
            #[cfg(feature = "first-save")]
            {
                focus.save_state = platform.save(focus).await;
            }
            let state = crate::config::save_state(focus);
            config.respond(id, &Response::Save(state)).await?;
        }
        After::Loader => {
            if focus.take_bootloader_request() {
                platform.enter_loader().await;
                focus.set_bootloader_available(false);
            }
        }
    }
    Ok(())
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
