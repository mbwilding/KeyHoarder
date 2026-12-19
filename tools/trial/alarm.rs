use super::*;
use burst::profile::print;
use core::{pin::Pin, task::Context};
use embassy_nrf::{
    gpio::{Input, Pull},
    pac,
};
use embassy_time::{Instant, Timer};
use neuron_wireless::diagnostics::live;

const RTC: usize = 0x20004000;
const CLOCK: usize = 0x20006000;
const COUNTER: usize = RTC + 0x504;
const EVENT: usize = RTC + 0x140;
const CC: usize = RTC + 0x540;
const IRQ17: u32 = 1 << 17;
const CC0: u32 = 1 << 16;
const SET: usize = RTC + 0x304;
const CLEAR: usize = RTC + 0x308;

#[embassy_executor::task]
async fn wired() {
    let p = unsafe { embassy_nrf::Peripherals::steal() };
    let events = Events::new();
    events.set_configured(true);
    include_housekeeping!();
    bridge
        .run_with_housekeeping(one, two, now_ms, housekeeping)
        .await
}

fn service(thread: &'static Executor, traffic: bool) {
    if traffic {
        for (i, base) in BASE.into_iter().enumerate() {
            put(base + 0x400, 1);
            handoff::receive(i, &[255, 255], false);
        }
        put(PEND, MASK[0] | MASK[1]);
    }
    unsafe { thread.poll() };
    if traffic {
        for base in BASE {
            assert_eq!(get(base + END), 0);
            assert_eq!(get(base + RELEASE), 1);
        }
    }
}

const MPU: usize = 0xe000ed90;
const RETRIES: usize = 0x20009000;

fn watch_compare() {
    put(0x20008000 + 12, fault as *const () as u32);
    put(MPU + 8, 0);
    put(MPU + 12, CC as u32);
    put(MPU + 16, (6 << 24) | (4 << 1) | 1);
    put(MPU + 4, 5);
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

#[unsafe(naked)]
unsafe extern "C" fn fault() {
    core::arch::naked_asm!(
        "push.w {{r4-r11}}",
        "mov r0,sp",
        "push {{r1,lr}}",
        "bl {}",
        "pop {{r1,lr}}",
        "pop.w {{r4-r11}}",
        "bx lr",
        sym compare_retry
    )
}

extern "C" fn compare_retry(frame: usize) {
    assert_eq!(get(0xe000ed28), 0x82);
    assert_eq!(get(0xe000ed34), CC as u32);
    let thread_mode = get(RETRIES + 8) == 1;
    assert_eq!(
        get(frame + 60) & 0x1ff,
        if thread_mode { 0 } else { 16 + 17 }
    );
    assert!(cortex_m::register::primask::read().is_inactive());
    let pc = get(frame + 56) as usize;
    let op = unsafe { read_volatile(pc as *const u16) };
    let (reg, size) = if op & 0xf800 == 0x6000 {
        (op & 7, 2)
    } else {
        assert_eq!(op & 0xfff0, 0xf8c0);
        (unsafe { read_volatile((pc + 2) as *const u16) } >> 12, 4)
    };
    let slot = match reg {
        0..=3 => reg + 8,
        4..=11 => reg - 4,
        12 => 12,
        14 => 13,
        _ => unreachable!(),
    };
    let value = get(frame + 4 * slot as usize);
    assert_eq!(value, 36);
    put(CC, value);
    put(frame + 56, pc as u32 + size);
    put(0xe000ed28, 0x82);
    put(0xe000ed2c, 1 << 30);
    let writes = get(RETRIES) + 1;
    put(RETRIES, writes);
    if get(RETRIES + 4) == 31 {
        if writes == 4 {
            for (i, base) in BASE.into_iter().enumerate() {
                put(base + 0x400, 1);
                handoff::receive(i, &[255, 255], false);
            }
            put(PEND, MASK[0] | MASK[1]);
        }
        if writes >= 4 {
            assert_eq!(get(PEND) & (MASK[0] | MASK[1]), MASK[0] | MASK[1]);
            for base in BASE {
                assert_eq!(get(base + END), 1);
                assert_eq!(get(base + RELEASE), 0);
            }
        }
    }
    if get(RETRIES + 4) != 0 {
        if writes == 64 {
            assert_eq!(live().passes, 1);
            assert_eq!(get(COUNTER), 33);
            let id = get(RETRIES + 4);
            print(format_args!(
                "alarm {id} passed stalled after {writes} writes"
            ));
            passed()
        }
    } else if writes == 8 {
        put(COUNTER, 34);
        put(MPU + 4, 0);
    }
}

fn fire() {
    assert_eq!(get(SET), CC0);
    put(SET, 0);
    put(EVENT, 1);
    put(PEND, IRQ17);
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
    assert_eq!(get(EVENT), 0);
    assert_eq!(get(PEND) & IRQ17, 0);
    assert_eq!(get(CLEAR), CC0);
    put(CLEAR, 0);
}

pub(super) fn run(thread: &'static Executor, config: u32) -> ! {
    let id = config >> 2;
    let case = match id {
        30 | 31 => 10,
        32 | 33 => 0,
        _ => id % 15,
    };
    let traffic = id >= 15 && id != 30;
    assert_eq!(pac::RTC1.as_ptr() as usize, RTC);
    assert_eq!(pac::CLOCK.as_ptr() as usize, CLOCK);
    assert_eq!(pac::POWER.as_ptr() as usize, 0x20007000);
    put(CLOCK + 0x414, 1);
    put(CLOCK + 0x418, 65536);
    put(CLOCK + 0x41c, 1);
    put(CLOCK + 0x518, 1);
    put(0x20007438, 3);
    put(0x20100510, 3 << 28);
    put(COUNTER, 0);
    let inherited = match case {
        0 => 0,
        2 | 4 => 1638,
        _ => 3277,
    };
    put(CC, inherited);
    if case != 0 && case != 6 {
        put(SET, CC0);
        put(RTC + 0x340, CC0);
    }
    if matches!(case, 3 | 4 | 6) {
        put(EVENT, 1);
    }
    if matches!(case, 3..=5) {
        put(PEND, IRQ17);
    }
    embassy_nrf::alarm_init();
    assert_eq!(get(SET), 0x80002);
    assert_eq!(get(RTC), 1);
    assert_eq!(get(RTC + 8), 1);
    assert_eq!(get(0xe000e100) & IRQ17, IRQ17);
    assert_eq!(get(PEND) & IRQ17, 0);
    assert_eq!(get(EVENT), u32::from(case == 6));
    assert_eq!(get(CLEAR), if matches!(case, 3 | 4) { CC0 } else { 0 });
    put(CLEAR, 0);
    put(SET, 0);
    put(COUNTER, 1);
    thread.spawner().spawn(wired().unwrap());
    service(thread, false);
    assert_eq!(live().passes, 1);
    assert_eq!(live().last_tick, 1);
    assert_eq!(get(CC), 34);
    assert_eq!(get(SET), CC0);
    if case == 6 {
        fire();
        assert_eq!(get(CC), 34);
    }
    if case == 11 {
        put(PEND, IRQ17);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        assert_eq!(get(CLEAR), 0);
        assert_eq!(get(CC), 34);
    }
    let inject = match case {
        7 => 1,
        8 => 30,
        9 => 31,
        10 => 32,
        _ => 0,
    };
    let expected = match (case, traffic) {
        (14, _) | (13, false) => 0,
        (12, false) => 40,
        (12 | 13, true) => 37,
        (9, _) => 34,
        _ => 33,
    };
    let duration = if case <= 6 && id < 30 { 3300 } else { 150 };
    let mut first = 0;
    let mut passes = 1;
    let mut next = 34;
    let mut packets = 0;
    for elapsed in 1..=duration {
        let tick = 1 + elapsed;
        if case != 14 {
            put(COUNTER, tick);
        }
        if id >= 32 && elapsed == 32 {
            put(RETRIES + 8, 1);
            if id == 33 {
                put(RETRIES + 4, id);
            }
            watch_compare();
            service(thread, true);
            packets += 1;
            assert_eq!(get(RETRIES), 8);
            assert_eq!(get(COUNTER), 34);
            continue;
        }
        if elapsed == inject && case == 10 {
            if id >= 30 {
                put(RETRIES + 4, id);
            }
            watch_compare();
            fire();
            assert_eq!(get(RETRIES), 8);
            assert_eq!(get(COUNTER), 34);
            continue;
        }
        if elapsed == inject {
            fire();
            assert_eq!(get(SET), CC0);
            next = 34.max(tick + 3);
            assert_eq!(get(CC), next);
        }
        if tick == get(CC) && case != 14 {
            put(EVENT, 1);
        }
        let due = get(EVENT) != 0 && case != 13 && (case != 12 || elapsed >= 40);
        if due {
            fire();
        }
        if case == 12 && elapsed == 40 && traffic {
            assert_eq!(get(CC), 0xff_ffff);
        }
        let arrivals = traffic && matches!(elapsed % 33, 4 | 14 | 24);
        if arrivals {
            packets += 1;
        }
        service(thread, arrivals);
        if case == 12 && elapsed == 40 && traffic {
            assert_eq!(get(CC), next);
        }
        let sample = live();
        if sample.passes != passes {
            assert_eq!(get(SET), CC0);
            assert_eq!(sample.passes, passes + 1);
            assert_eq!(sample.last_tick, tick);
            assert_eq!(elapsed, expected + (passes - 1) * 33);
            if first == 0 {
                first = elapsed;
            }
            passes += 1;
            next = tick + 33;
            assert_eq!(get(CC), if get(EVENT) == 1 { 34 } else { next });
        }
    }
    assert_eq!(first, expected);
    assert_eq!(
        passes,
        if expected == 0 {
            1
        } else {
            2 + (duration - expected) / 33
        }
    );
    assert_eq!(live().counter, if case == 14 { 1 } else { duration + 1 });
    assert_eq!(live().status, 65536);
    assert_eq!(live().prescaler, 0);
    for port in [Port::One, Port::Two] {
        assert_eq!(defy_core::diagnostics::port(port).lengths()[2], packets);
    }
    print(format_args!(
        "alarm {id} passed first {first} passes {passes} packets {packets}"
    ));
    passed()
}
