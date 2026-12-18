use super::{Delivery, Display, Update};
use defy_protocol::{MAX_PAYLOAD, Packet, Side, rf};

#[derive(Default)]
pub struct RadioLighting([Delivery; 2]);

impl RadioLighting {
    fn hand(&mut self, side: Side) -> &mut Delivery {
        &mut self.0[usize::from(side == Side::Right)]
    }

    pub fn connected(&mut self, side: Side) {
        let hand = self.hand(side);
        hand.start();
        hand.sent(Update::Brightness);
    }

    pub fn disconnected(&mut self, side: Side) {
        *self.hand(side) = Delivery::default();
    }

    pub fn retry(&mut self, side: Side) {
        self.hand(side).retry();
    }

    pub fn refresh_mode(&mut self) {
        for hand in &mut self.0 {
            hand.mode();
        }
    }

    pub fn service(
        &mut self,
        display: &mut Display,
        online: bool,
        both_wired: bool,
        mut accept: impl FnMut(Side, Packet<'_>) -> bool,
    ) -> [Option<Update>; 2] {
        let dirty = core::mem::take(&mut display.radio_dirty);
        [Side::Left, Side::Right].map(|side| {
            let hand = self.hand(side);
            hand.mark(dirty);
            let (update, _) = hand.next(online && display.state.mode_available())?;
            let mut buf = [0; MAX_PAYLOAD];
            let packet = display
                .state
                .packet(side, update, both_wired, online, false, &mut buf)?;
            if accept(
                side,
                Packet {
                    device: rf::side_device(side),
                    ..packet
                },
            ) {
                hand.sent(update);
                Some(update)
            } else {
                None
            }
        })
    }
}
