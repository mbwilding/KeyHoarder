use unicorn_engine::{Arch, ArmCpuModel, Mode, RegisterARM};
pub use unicorn_engine::{HookType, Prot, RegisterARM::*, Unicorn};

pub type Cpu = Unicorn<'static, ()>;
pub const FLASH: u32 = 0x1000_0000;
pub const RAM: u32 = 0x2000_0000;

fn cortex(model: ArmCpuModel) -> Cpu {
    let mut uc = Unicorn::new(Arch::ARM, Mode::THUMB | Mode::MCLASS).unwrap();
    uc.ctl_set_cpu_model(model as i32).unwrap();
    uc
}

pub fn cortex_m4() -> Cpu {
    cortex(ArmCpuModel::CORTEX_M4)
}

pub fn cpu() -> Cpu {
    let mut uc = cortex(ArmCpuModel::CORTEX_M0);
    uc.map(FLASH, 0x40000, Prot::EXEC | Prot::READ);
    uc.map(RAM, 0x42000, Prot::READ | Prot::WRITE);
    uc.set(SP, RAM + 0x40000);
    uc
}

pub trait Arm {
    fn reg(&self, reg: RegisterARM) -> u32;
    fn set(&mut self, reg: RegisterARM, value: u32);
    fn map(&mut self, address: u32, size: u32, prot: Prot);
    fn read(&self, address: u32, n: usize) -> Vec<u8>;
    fn write(&mut self, address: u32, data: &[u8]);
    fn word(&self, address: u32) -> u32;
    fn put(&mut self, address: u32, value: u32);
    fn run(&mut self, start: u32, stop: u32, count: usize);
}

impl Arm for Unicorn<'_, ()> {
    fn reg(&self, reg: RegisterARM) -> u32 {
        self.reg_read(reg).unwrap() as u32
    }

    fn set(&mut self, reg: RegisterARM, value: u32) {
        self.reg_write(reg, value.into()).unwrap();
    }

    fn map(&mut self, address: u32, size: u32, prot: Prot) {
        self.mem_map(address.into(), size.into(), prot).unwrap();
    }

    fn read(&self, address: u32, n: usize) -> Vec<u8> {
        self.mem_read_as_vec(address.into(), n).unwrap()
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        self.mem_write(address.into(), data).unwrap();
    }

    fn word(&self, address: u32) -> u32 {
        let mut bytes = [0; 4];
        self.mem_read(address.into(), &mut bytes).unwrap();
        u32::from_le_bytes(bytes)
    }

    fn put(&mut self, address: u32, value: u32) {
        self.write(address, &value.to_le_bytes());
    }

    fn run(&mut self, start: u32, stop: u32, count: usize) {
        if let Err(e) = self.emu_start(start.into(), stop.into(), 0, count) {
            panic!(
                "Emulation failed at {:#x} from {start:#x} to {stop:#x}: {e:?}",
                self.reg(PC)
            );
        }
    }
}
