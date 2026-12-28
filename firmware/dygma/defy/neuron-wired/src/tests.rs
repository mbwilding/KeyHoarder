use super::*;
use embassy_futures::block_on;
use embedded_storage_async::nor_flash::{ErrorType, NorFlashErrorKind as Error, ReadNorFlash};

struct Flash([u8; 2 * SLOTS.slot_size as usize]);

fn index(address: u32) -> usize {
    address.checked_sub(SLOTS.base).unwrap() as usize
}

impl ErrorType for Flash {
    type Error = Error;
}

impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 1;

    fn capacity(&self) -> usize {
        FLASH_SIZE
    }

    async fn read(&mut self, offset: u32, data: &mut [u8]) -> Result<(), Error> {
        let start = index(offset);
        data.copy_from_slice(&self.0[start..start + data.len()]);
        Ok(())
    }
}

impl NorFlash for Flash {
    const WRITE_SIZE: usize = 1;
    const ERASE_SIZE: usize = 4096;

    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        assert_eq!(from % 4096, 0);
        assert_eq!(to % 4096, 0);
        self.0[index(from)..index(to)].fill(0xff);
        Ok(())
    }

    async fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), Error> {
        let start = index(offset);
        for (dest, byte) in self.0[start..start + data.len()].iter_mut().zip(data) {
            assert_eq!(*dest, 0xff);
            *dest = *byte;
        }
        Ok(())
    }
}

#[test]
fn saves_remain_in_reserved_slots_and_recover_from_corruption() {
    let mut settings = Configuration::new();
    let flash = Flash([0xff; 2 * SLOTS.slot_size as usize]);
    let mut controller = block_on(Controller::boot(flash, &mut settings));
    assert_eq!(settings.save_state, SaveState::Ready);
    assert_eq!(block_on(controller.save(&mut settings)), SaveState::Saved);
    let first = controller.current.unwrap();
    assert_eq!(block_on(controller.save(&mut settings)), SaveState::Saved);
    let second = controller.current.unwrap();
    assert_ne!(first.slot, second.slot);
    let mut controller = block_on(Controller::boot(controller.flash, &mut settings));
    assert_eq!(settings.save_state, SaveState::Loaded);
    assert_eq!(controller.current, Some(second));
    controller.flash.0
        [second.slot * SLOTS.slot_size as usize + settings_store::PAYLOAD as usize] ^= 1;
    let controller = block_on(Controller::boot(controller.flash, &mut settings));
    assert_eq!(controller.current, Some(first));
    assert_eq!(settings.save_state, SaveState::Loaded);
}
