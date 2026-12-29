use crate::{Events, ble_host::pairing::Keypad};
use core::cell::Cell;
use dygma_protocol::bluetooth_lights::{BLUE, BREATHE, GREEN, OFF, RED, WHITE};

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(crate) struct BluetoothState {
    pub saved: [bool; 5],
    pub slot: Option<u8>,
    pub connected: bool,
    pub wireless: bool,
    pub flash: Option<(u8, bool)>,
}

impl BluetoothState {
    fn ambient(self) -> u8 {
        if let Some((_, on)) = self.flash {
            return if on { RED } else { OFF };
        }
        if self.connected || !self.wireless {
            return 0;
        }
        BREATHE
            | match self.slot {
                None => RED,
                Some(i) if self.saved[usize::from(i)] => WHITE,
                Some(_) => BLUE,
            }
    }

    fn colour(self, action: u8) -> u8 {
        if let Some((slot, on)) = self.flash
            && slot == action % 5
        {
            return if on { RED } else { OFF };
        }
        if action >= 5 {
            RED
        } else if self.slot == Some(action) {
            if self.connected {
                GREEN
            } else {
                self.ambient()
            }
        } else if self.saved[usize::from(action)] {
            WHITE
        } else {
            BLUE
        }
    }
}

#[derive(Default)]
pub(super) struct Overlay(Cell<Option<BluetoothState>>);

#[test]
fn slot_and_ambient_colours_follow_connection_and_clear() {
    let mut state = BluetoothState::default();
    state.saved[2] = true;
    assert_eq!(state.ambient(), 0);
    assert_eq!(
        (state.colour(0), state.colour(2), state.colour(7)),
        (BLUE, WHITE, RED)
    );
    state.wireless = true;
    assert_eq!(state.ambient(), RED | BREATHE);
    state.slot = Some(0);
    assert_eq!([state.colour(0), state.ambient()], [BLUE | BREATHE; 2]);
    state.slot = Some(2);
    assert_eq!([state.colour(2), state.ambient()], [WHITE | BREATHE; 2]);
    state.connected = true;
    assert_eq!((state.colour(2), state.ambient()), (GREEN, 0));
    for (on, colour) in [(true, RED), (false, OFF)] {
        state.flash = Some((0, on));
        assert_eq!(
            [state.colour(0), state.colour(5), state.ambient()],
            [colour; 3]
        );
        assert_eq!(state.colour(2), GREEN);
    }
}

impl Overlay {
    pub(super) fn update(&self, events: &Events, keypad: Option<&Keypad>) {
        if keypad.is_some_and(|pad| !pad.is_direct()) {
            return;
        }
        let settings = &events.maintenance;
        let state = keypad.map_or_else(
            || BluetoothState {
                saved: settings.bluetooth_slots.get(),
                ..Default::default()
            },
            Keypad::lights_state,
        );
        if self.0.replace(Some(state)) != Some(state) {
            events.bluetooth_palette(core::array::from_fn(|i| {
                if i == 10 {
                    state.ambient()
                } else {
                    state.colour(i as u8)
                }
            }));
        }
    }
}
