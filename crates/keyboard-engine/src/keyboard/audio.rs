use crate::geometry::{COLUMNS, ROWS};
use hid_reports::names::{AUDIO_TOGGLE, MUSIC_MODE, MUSIC_TOGGLE};

#[derive(Default)]
pub struct Audio {
    muted: bool,
    playing: bool,
    mode: u8,
    key: Option<usize>,
}

impl Audio {
    pub(super) fn control(&mut self, code: u16) -> bool {
        match code {
            AUDIO_TOGGLE => {
                self.muted = !self.muted;
                if self.muted {
                    self.stop();
                }
            }
            MUSIC_TOGGLE if !self.muted => {
                self.playing = !self.playing;
                self.key = None;
            }
            MUSIC_MODE => self.mode = (self.mode + 1) % 4,
            _ => return false,
        }
        true
    }

    pub(super) fn stop(&mut self) {
        self.playing = false;
        self.key = None;
    }

    pub(super) fn note(&mut self, position: usize, code: u16) -> bool {
        if !self.playing || !(4..=0xdd).contains(&(code & 0xff)) || code >= 0x2000 {
            return false;
        }
        self.key = Some(position);
        true
    }

    pub(super) fn release(&mut self, position: usize) {
        if self.key == Some(position) {
            self.key = None;
        }
    }

    pub fn half_period_us(&self) -> Option<u32> {
        let key = self.key?;
        let row = ROWS - 1 - key / COLUMNS;
        let col = key % COLUMNS;
        let semitones = match self.mode {
            0 => row * 12 + col / 7 * 12 + [0, 2, 4, 5, 7, 9, 11][col % 7],
            1 => row * 12 + col,
            2 => row * 5 + col,
            _ => row * 7 + col,
        };
        const C2: [u32; 12] = [
            7645, 7215, 6810, 6428, 6067, 5727, 5405, 5102, 4816, 4545, 4290, 4049,
        ];
        Some(C2[semitones % 12] >> (semitones / 12))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn music_releases_notes_and_leaves_layer_and_loader_keys_alone() {
        let mut audio = Audio::default();
        assert!(!audio.note(1, 4));
        assert!(audio.control(MUSIC_TOGGLE));
        assert!(audio.note(1, 4));
        let first = audio.half_period_us().unwrap();
        assert!(audio.control(MUSIC_MODE));
        assert_ne!(audio.half_period_us(), Some(first));
        assert!(!audio.note(0, hid_reports::names::MOMENTARY_LAYER));
        assert!(!audio.note(0, hid_reports::names::BOOTLOADER));
        audio.release(1);
        assert_eq!(audio.half_period_us(), None);
        assert!(audio.note(2, 5));
        assert!(audio.control(AUDIO_TOGGLE));
        assert!(!audio.note(0, 5));
        assert_eq!(audio.half_period_us(), None);
        assert!(audio.control(AUDIO_TOGGLE));
        assert!(audio.control(MUSIC_TOGGLE));
        assert!(audio.note(0, 5));
    }
}
