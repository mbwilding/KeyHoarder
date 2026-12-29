use super::*;
use embassy_futures::block_on;

#[derive(Default)]
struct Device {
    statuses: std::collections::VecDeque<Vec<u8>>,
    clears: usize,
    data: Vec<u8>,
    state: u8,
    start: u32,
    addr: usize,
    erases: usize,
    started: bool,
    corrupt: bool,
}
impl Bus for Device {
    async fn read(&mut self, request: u8, value: u16, len: u16) -> Result<Vec<u8>, String> {
        match request {
            STATUS => {
                assert_eq!((value, len), (0, 6));
                Ok(self
                    .statuses
                    .pop_front()
                    .unwrap_or_else(|| vec![0, 0, 0, 0, self.state, 0]))
            }
            UPLOAD => {
                assert_eq!(usize::from(len), PAGE);
                assert!(matches!(self.state, 2 | 9));
                self.state = 9;
                let pos = self.addr + usize::from(value - 2) * PAGE;
                Ok(self.data[pos..pos + PAGE].to_vec())
            }
            _ => panic!(),
        }
    }
    async fn write(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String> {
        match (request, value, data) {
            (CLEAR_STATUS, 0, []) => {
                self.clears += 1;
                self.state = 2;
            }
            (ABORT, 0, []) => self.state = 2,
            (DOWNLOAD, 0, [cmd, addr @ ..]) => {
                let pos = (u32::from_le_bytes(addr.try_into().unwrap()) - self.start) as usize;
                match *cmd {
                    ADDRESS => self.addr = pos,
                    ERASE => {
                        assert!(pos + PAGE <= (SETTINGS - self.start) as usize);
                        self.data[pos..pos + PAGE].fill(255);
                        self.erases += 1;
                    }
                    _ => panic!(),
                }
                self.state = 5;
            }
            (DOWNLOAD, 2, []) => {
                assert_eq!(self.addr, 0);
                self.started = true;
                self.state = 7;
            }
            (DOWNLOAD, 2, bytes) => {
                self.data[self.addr..self.addr + PAGE].copy_from_slice(bytes);
                if self.corrupt && self.addr == 0 {
                    *self.data.last_mut().unwrap() ^= 1;
                }
                self.state = 5;
            }
            _ => panic!(),
        }
        Ok(())
    }
    async fn wait(&self, _: u32) {}
    fn progress(&mut self, _: Step, _: usize, _: usize) {}
}

const MOONLANDER_ERROR: [u8; 6] = [0x0a, 0, 0, 0, 0x0a, 0];

#[test]
fn clears_the_moonlander_entry_error_once_and_requires_idle() {
    let mut bus = Device {
        statuses: [MOONLANDER_ERROR.to_vec()].into(),
        ..Device::default()
    };
    block_on(bus.idle(true)).unwrap();
    assert_eq!(bus.clears, 1);
    for next in [MOONLANDER_ERROR.to_vec(), vec![0, 0, 0, 0, 5, 0], vec![]] {
        bus.statuses = [MOONLANDER_ERROR.to_vec(), next].into();
        bus.clears = 0;
        assert!(block_on(bus.idle(true)).is_err());
        assert_eq!(bus.clears, 1);
    }
    for reply in [
        vec![10, 0, 0],
        vec![10, 0, 0, 0, 2, 0],
        vec![0, 0, 0, 0, 10, 0],
    ] {
        bus.statuses = [reply].into();
        bus.clears = 0;
        assert!(block_on(bus.idle(true)).is_err());
        assert_eq!(bus.clears, 0);
    }
}

#[test]
fn errors_during_transfers_and_verification_are_never_cleared() {
    let target = crate::targets()
        .find(|t| t.keyboard.model == "moonlander")
        .unwrap();
    let layout = Layout::for_target(target).unwrap();
    let mut bus = Device {
        statuses: [
            MOONLANDER_ERROR.to_vec(),
            MOONLANDER_ERROR.to_vec(),
            MOONLANDER_ERROR.to_vec(),
        ]
        .into(),
        start: layout.start,
        ..Device::default()
    };
    let why = block_on(bus.command(ADDRESS, layout.start)).unwrap_err();
    assert!(why.contains("0x0A"));
    assert!(block_on(bus.idle(false)).is_err());
    assert!(block_on(bus.scan(layout, Step::Verify, |_, _| {})).is_err());
    assert_eq!((bus.clears, bus.erases, bus.started), (0, 0, false));
}

#[test]
fn protects_both_layouts_and_checks_the_entire_flash() {
    for (name, usb, map) in [
        (
            "moonlander",
            (0x0483, 0xdf11),
            "@Internal Flash   /0x08000000/128*0002Kg",
        ),
        (
            "voyager-classic",
            (0x3297, 0x0791),
            "@Internal Flash   /0x08002000/124*0002Kg",
        ),
    ] {
        let target = crate::targets().find(|t| t.keyboard.model == name).unwrap();
        let layout = Layout::for_target(target).unwrap();
        assert!(layout.matches(usb, map));
        assert!(layout.matches(usb, &format!("{map}\0")));
        assert!(!layout.matches((0x3297, 0x1791), map));
        assert!(!layout.matches(usb, &map.replace("0002", "0004")));
        let mut image = vec![7; PAGE + 444];
        image[..4].copy_from_slice(&0x20008000u32.to_le_bytes());
        image[4..8].copy_from_slice(&(layout.start + 393).to_le_bytes());
        for (pos, part) in [
            (512, target.keyboard.name),
            (700, target.keyboard.usb_manufacturer),
        ] {
            image[pos..pos + part.len()].copy_from_slice(part.as_bytes());
        }
        let mut device = Device {
            data: vec![4; layout.size()],
            state: 2,
            start: layout.start,
            ..Device::default()
        };
        assert!(block_on(Inspection::read(&mut device, target)).is_err());
        let label: Vec<u8> = target
            .profile
            .hardware
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        device.data[PAGE - 3..PAGE - 3 + label.len()].copy_from_slice(&label);
        assert!(block_on(Inspection::read(&mut device, target)).is_err());
        let (vid, pid) = target.usb();
        device.data[12..16].copy_from_slice(&[vid.to_le_bytes(), pid.to_le_bytes()].concat());
        if name == "moonlander" {
            device.statuses.push_back(MOONLANDER_ERROR.to_vec());
        }
        let inspection = block_on(Inspection::read(&mut device, target)).unwrap();
        assert_eq!(device.clears, usize::from(name == "moonlander"));
        assert!(!inspection.is_update());
        let original = device.data.clone();
        assert_eq!(inspection.pages.len(), layout.size() / PAGE);
        assert!(block_on(program(&mut device, &inspection, &vec![1; 0x1c001])).is_err());
        for offset in [0, layout.size() - 1] {
            device.data[offset] ^= 1;
            assert!(block_on(program(&mut device, &inspection, &image)).is_err());
            device.data[offset] ^= 1;
        }
        assert_eq!(device.erases, 0);
        device.corrupt = true;
        assert!(block_on(program(&mut device, &inspection, &image)).is_err());
        assert!(!device.started);
        device.data = original.clone();
        device.corrupt = false;
        device.erases = 0;
        if name == "moonlander" {
            device.statuses.push_back(MOONLANDER_ERROR.to_vec());
        }
        block_on(program(&mut device, &inspection, &image)).unwrap();
        assert_eq!(device.clears, if name == "moonlander" { 2 } else { 0 });
        assert!(device.started);
        assert_eq!(device.erases, 2);
        assert!(device.data[..image.len()] == image);
        assert!(device.data[image.len()..2 * PAGE].iter().all(|&b| b == 255));
        assert!(device.data[2 * PAGE..] == original[2 * PAGE..]);
        device.state = 2;
        assert!(
            block_on(Inspection::read(&mut device, target))
                .unwrap()
                .is_update()
        );
    }
}
