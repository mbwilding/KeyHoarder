use core::cell::{Cell, RefCell};
use heapless::Deque;
use keyboard_engine::geometry::{COLUMNS, ROWS};
use keyboard_settings::SideEvent;

pub type Inputs = keyboard_links::Inputs<ROWS, COLUMNS>;
#[derive(Default)]
pub struct SideEvents {
    mode: Cell<u8>,
    levels: Cell<Option<[[u8; 2]; 2]>>,
    brightness_pending: Cell<bool>,
    pub(super) refresh_levels: Cell<bool>,
    edits: RefCell<Deque<SideEvent, 127>>,
}

impl SideEvents {
    pub fn take_level_refresh(&self) -> bool {
        self.refresh_levels.take()
    }

    pub fn saving_mode(&self) -> u8 {
        self.mode.get()
    }
    pub fn levels(&self) -> Option<[[u8; 2]; 2]> {
        self.levels.get()
    }
    pub fn take_edit(&self) -> Option<SideEvent> {
        if self.brightness_pending.take() {
            return self.levels.get().map(SideEvent::Brightness);
        }
        self.edits.borrow_mut().pop_front()
    }

    pub(crate) fn load(&self, config: &keyboard_settings::Configuration) {
        self.mode.set(config.saving_mode());
        self.levels.set(Some(config.brightness()));
    }

    pub(crate) fn record(&self, event: &SideEvent, inputs: &mut Inputs) {
        match *event {
            SideEvent::BatteryStatus(side) => {
                inputs.request(side);
                return;
            }
            SideEvent::Keyscan(_) => (),
            SideEvent::BatterySaving(mode) => self.mode.set(mode),
            SideEvent::Brightness(levels) => {
                self.levels.set(Some(levels));
                self.brightness_pending.set(true);
                return;
            }
        }
        let _ = self.edits.borrow_mut().push_back(*event);
    }
}
