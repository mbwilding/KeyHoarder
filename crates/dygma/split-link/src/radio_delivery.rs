use crate::half_lighting::HalfLighting;
use dygma_protocol::{MAX_PAYLOAD, Packet, Side, rf};
use keyboard_engine::{
    delivery::{BRIGHTNESS, Delivery, Display},
    lighting::Update,
};

#[derive(Default)]
pub struct RadioLighting([Delivery; 2]);

impl RadioLighting {
    fn hand(&mut self, side: Side) -> &mut Delivery {
        &mut self.0[usize::from(side == Side::Right)]
    }

    pub fn connected(&mut self, side: Side, sleeping: bool) {
        let hand = self.hand(side);
        hand.start();
        hand.set_sleep(sleeping);
        hand.sent(Update::Brightness);
    }

    pub fn disconnected(&mut self, side: Side) {
        *self.hand(side) = Delivery::default();
    }

    pub fn retry(&mut self, side: Side) {
        self.hand(side).retry();
    }

    pub fn broadcast_brightness(&mut self, display: &mut Display, accepted: [bool; 2]) {
        if display.radio_dirty() & BRIGHTNESS != 0 || accepted.contains(&false) {
            display.clear_radio_dirty(BRIGHTNESS);
            for (hand, sent) in self.0.iter_mut().zip(accepted) {
                if sent {
                    hand.sent(Update::Brightness);
                } else {
                    hand.brightness();
                }
            }
        }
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
        let dirty = display.take_radio_dirty();
        let sleep = display.take_radio_sleep();
        [Side::Left, Side::Right].map(|side| {
            let hand = self.hand(side);
            hand.mark(dirty);
            if let Some(requested) = sleep {
                hand.set_sleep(requested && !both_wired);
            }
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
