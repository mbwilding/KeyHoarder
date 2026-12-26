use crate::cpu::*;
use crate::loader::{SIO, TIMER, execute};
use crate::stock::{BASE, copy_memory, hooks, scanner};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub fn stock_matrix(
    package: &[u8],
    switches: &[(u32, u32, u32)],
    duration: u32,
) -> Vec<(u32, u32)> {
    let mut uc = scanner(package);
    uc.map(TIMER & !4095, 4096, Prot::ALL);
    uc.map(SIO, 4096, Prot::ALL);
    let edges = Rc::new(RefCell::new(Vec::new()));
    let reads = Rc::new(Cell::new(0));
    let switches = Rc::new(switches.to_vec());
    let report = Rc::clone(&edges);
    let count = Rc::clone(&reads);
    hooks(
        &mut uc,
        &[
            0x3b84, 0x3b8c, 0x3db0, 0x382c, 0x3678, 0x3be4, 0x3bec, 0xa964, 0x10814,
        ],
        move |uc, addr, _| {
            let now = uc.word(TIMER) / 1000;
            match addr as u32 - BASE {
                0x3b84 => {
                    let config = uc.read(uc.reg(R1), 4);
                    let pin = RAM + 0x100 + 16 * u32::from(config[0]);
                    uc.write(pin, &config);
                    uc.put(uc.reg(R0), pin);
                }
                0x3b8c => {
                    let row = uc.read(uc.reg(R0), 1)[0];
                    let pressed = switches
                        .iter()
                        .filter(|&&(start, end, _)| row == 8 && (start..end).contains(&now))
                        .map(|v| v.2)
                        .sum::<u32>();
                    uc.put(SIO + 4, 255 - pressed);
                    return;
                }
                0x3db0 => {
                    count.set(count.get() + 1);
                    return;
                }
                0xa964 => uc.write(uc.reg(R0), &vec![0; uc.reg(R2) as usize]),
                0x10814 => {
                    assert_eq!(uc.reg(R1) & 255, 10, "stock matrix command");
                    report.borrow_mut().push((now, uc.reg(R2) & 255));
                }
                _ => {}
            }
            uc.set(PC, uc.reg(LR));
        },
    );
    hooks(&mut uc, &[0xa970], copy_memory);
    execute(&mut uc, 0x5000 + 0xfcf8, 0x5000 + 0xfd5e, 500);
    assert_eq!(uc.word(0x20002038), 20000, "stock debounce ticks");
    uc.set(SP, RAM + 0x40000);
    for now in 0..duration {
        uc.put(TIMER, now * 1000);
        uc.set(R0, 0x20001e70);
        uc.set(LR, FLASH + 1);
        execute(&mut uc, 0x5000 + 0xfdb4, 0, 5000);
    }
    assert_eq!(reads.get(), duration * 40, "stock column reads");
    edges.take()
}
