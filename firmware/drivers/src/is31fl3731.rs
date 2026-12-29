use crate::Bus;

const COMMAND: u8 = 0xfd;
const FUNCTION_PAGE: u8 = 0x0b;
const SHUTDOWN: u8 = 0x0a;

pub fn shut_down(bus: &mut impl Bus, address: u8) -> bool {
    bus.write(address, &[COMMAND, FUNCTION_PAGE]) && bus.write(address, &[SHUTDOWN, 0])
}

pub const CHANNELS: usize = 144;
const BLOCK: usize = 16;
pub type Frame = [u8; CHANNELS];

#[derive(Default)]
enum Stage {
    #[default]
    Unknown,
    Off,
    Configure,
    Select,
    Enable,
    ClearBlink,
    Paint,
    Wake,
    Resume,
    Ready,
}

pub struct Driver {
    stage: Stage,
    retry: Option<u32>,
    sent: Frame,
    cursor: usize,
}

impl Default for Driver {
    fn default() -> Self {
        Self {
            stage: Stage::Unknown,
            retry: None,
            sent: [0; CHANNELS],
            cursor: 0,
        }
    }
}

impl Driver {
    pub fn invalidate(&mut self) {
        self.stage = Stage::Unknown;
    }

    pub fn step(
        &mut self,
        bus: &mut impl Bus,
        address: u8,
        now: u32,
        on: bool,
        frame: &Frame,
        enabled: &[u8; 19],
    ) -> bool {
        use Stage::*;
        if let Some(start) = self.retry {
            if now.wrapping_sub(start) < 100 {
                return false;
            }
            self.retry = None;
        }
        let ok = if !on || matches!(self.stage, Unknown) {
            if matches!(self.stage, Off) {
                return false;
            }
            self.stage = Off;
            shut_down(bus, address)
        } else {
            let mut write = |bytes: &[u8]| bus.write(address, bytes);
            match self.stage {
                Unknown => unreachable!(),
                Off => {
                    self.stage = Configure;
                    write(&[0, 0, 0])
                }
                Configure => {
                    self.stage = Select;
                    write(&[5, 0, 0]) && write(&[8, 0, 0])
                }
                Select => {
                    self.stage = Enable;
                    write(&[COMMAND, 0])
                }
                Enable => {
                    self.stage = ClearBlink;
                    write(enabled)
                }
                ClearBlink => {
                    self.stage = Paint;
                    self.cursor = 0;
                    let mut blank = [0; 19];
                    blank[0] = 0x12;
                    write(&blank)
                }
                Paint | Ready => {
                    let initial = matches!(self.stage, Paint);
                    for _ in 0..CHANNELS / BLOCK {
                        let at = self.cursor;
                        self.cursor = (at + BLOCK) % CHANNELS;
                        let data = &frame[at..at + BLOCK];
                        if initial || self.sent[at..at + BLOCK] != *data {
                            let mut packet = [0; BLOCK + 1];
                            packet[0] = 0x24 + at as u8;
                            packet[1..].copy_from_slice(data);
                            self.sent[at..at + BLOCK].copy_from_slice(data);
                            if initial && self.cursor == 0 {
                                self.stage = Wake;
                            }
                            return self.result(now, write(&packet));
                        }
                    }
                    return false;
                }
                Wake => {
                    self.stage = Resume;
                    write(&[COMMAND, FUNCTION_PAGE]) && write(&[SHUTDOWN, 1])
                }
                Resume => {
                    self.stage = Ready;
                    write(&[COMMAND, 0])
                }
            }
        };
        self.result(now, ok)
    }

    fn result(&mut self, now: u32, ok: bool) -> bool {
        if !ok {
            self.stage = Stage::Unknown;
            self.retry = Some(now);
        }
        true
    }
}
