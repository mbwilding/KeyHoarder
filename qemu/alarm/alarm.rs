use super::*;
use burst::profile::print;
use core::{pin::Pin, task::Context};
use embassy_nrf::{
    gpio::{Input, Pull},
    pac,
};
use embassy_time::{Instant, Timer};
use dygma_neuron_wireless::diagnostics::live;

const RTC: usize = 0x20004000;
const CLOCK: usize = 0x20006000;
const COUNTER: usize = RTC + 0x504;
const EVENT: usize = RTC + 0x140;
const CC: usize = RTC + 0x540;
const IRQ17: u32 = 1 << 17;
const CC0: u32 = 1 << 16;
const SET: usize = RTC + 0x304;
const CLEAR: usize = RTC + 0x308;

use burst::{traffic as power, usb};
use embassy_sync::waitqueue::AtomicWaker;
static USB_WAKE: AtomicWaker = AtomicWaker::new();
const REPLY: usize = 0x2000a000;

fn capture(offset: usize, bytes: &[u8]) {
    assert!(offset + bytes.len() <= 512);
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), (REPLY + offset) as *mut u8, bytes.len())
    };
}

fn query(thread: &'static Executor, bus: &usb::Traffic) -> [u16; 80] {
    bus.output_len.set(0);
    bus.input.set(b"hardware.spi\n");
    for _ in 0..16 {
        USB_WAKE.wake();
        service(thread, false);
        let bytes =
            unsafe { core::slice::from_raw_parts(REPLY as *const u8, bus.output_len.get()) };
        if let Some(line) = bytes.strip_suffix(b"\r\n.\r\n") {
            let mut words = core::str::from_utf8(line).unwrap().split_ascii_whitespace();
            let result = core::array::from_fn(|_| words.next().unwrap().parse().unwrap());
            assert!(words.next().is_none());
            assert_eq!(result[0], 2);
            assert_eq!(
                u32::from(result[28]) | (u32::from(result[29]) << 16),
                live().counter
            );
            assert_eq!(
                u32::from(result[40]) | (u32::from(result[41]) << 16),
                live().passes
            );
            return result;
        }
    }
    panic!("missing diagnostic response")
}

#[embassy_executor::task]
async fn wired(bus: Option<&'static usb::Traffic>) {
    let p = unsafe { embassy_nrf::Peripherals::steal() };
    let events = Events::new();
    events.set_configured(true);
    include_housekeeping!();
    #[cfg(all(feature = "n2-reboot", not(feature = "first-save")))]
    frames::connect_as(&bridge, if get(ENTRY_ID) == 63 { [2, 1] } else { [1, 2] });
    let sockets = bridge.run_with_housekeeping(one, two, now_ms, housekeeping);
    if let Some(bus) = bus {
        let mut device = dygma_neuron_wireless::Usb::new([0; 2], &events, &power::Power);
        let mut flash = embassy_nrf::nvmc::Nvmc::new(p.NVMC);
        device.platform.inspect_settings_pages(&mut flash);
        #[cfg(feature = "n2-reboot")]
        device.platform.enable_n2_reboot(flash);
        core::future::poll_fn(|cx| {
            USB_WAKE.register(cx.waker());
            core::task::Poll::Ready(())
        })
        .await;
        embassy_futures::join::join(
            sockets,
            device.run(usb::DriverMock {
                traffic: bus,
                next_in: 0,
            }),
        )
        .await;
    } else {
        sockets.await;
    }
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
        34..=79 => 1,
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
    #[cfg(all(feature = "n2-reboot", not(feature = "first-save")))]
    if id >= 56 {
        entry_test(thread, id);
    }
    #[cfg(feature = "first-save")]
    if id >= 42 {
        save_test(thread, id);
    }
    if id >= 34 {
        silence(thread, id);
    }
    thread.spawner().spawn(wired(None).unwrap());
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
        assert_eq!(dygma_split_link::diagnostics::port(port).lengths()[2], packets);
    }
    print(format_args!(
        "alarm {id} passed first {first} passes {passes} packets {packets}"
    ));
    passed()
}

fn settings_fixture(id: u32) -> &'static [u8] {
    let (loader, uicr, marker, reply): (_, _, _, &[u8]) = match id {
        34 => (0x77000, u32::MAX, None, b"1 0x77000 blank blank "),
        35 => (
            0x77000,
            0x77000,
            Some(0x75000),
            b"1 0x77000 occupied blank ",
        ),
        36 => (
            0x77000,
            u32::MAX,
            Some(0x76ffc),
            b"1 0x77000 blank occupied ",
        ),
        37 => (
            0x75000,
            0x75000,
            Some(0x73ffc),
            b"1 0x75000 occupied occupied ",
        ),
        38 => (0x75000, u32::MAX, None, b"1 0x75000 blank blank "),
        39 => (0x77000, 0x75000, None, b"1 unknown "),
        40 => (u32::MAX, 0x77000, None, b"1 unknown "),
        41 => (0x76000, u32::MAX, None, b"1 unknown "),
        _ => unreachable!(),
    };
    put(0xff8, loader);
    put(0x20008014, uicr);
    if loader == 0x77000 || loader == 0x75000 {
        for addr in (loader as usize - 8192..loader as usize).step_by(4) {
            put(addr, u32::MAX);
        }
    }
    if let Some(addr) = marker {
        put(addr, 0x7fffffff);
    }
    if id == 37 {
        put(0x74000, 0xfffffffe);
    }
    reply
}

fn check_pages(
    thread: &'static Executor,
    bus: &usb::Traffic,
    command: &'static [u8],
    expected: &[u8],
) {
    bus.output_len.set(0);
    bus.input.set(command);
    for _ in 0..16 {
        USB_WAKE.wake();
        service(thread, false);
        let bytes =
            unsafe { core::slice::from_raw_parts(REPLY as *const u8, bus.output_len.get()) };
        if let Some(line) = bytes.strip_suffix(b"\r\n.\r\n") {
            assert_eq!(line, expected);
            return;
        }
    }
    panic!("missing page diagnostic");
}

fn silence(thread: &'static Executor, id: u32) -> ! {
    let expected = settings_fixture(id);
    let bus = cortex_m::singleton!(: usb::Traffic = usb::Traffic {
        verify_cdc: Some(capture), ..Default::default()
    })
    .unwrap();
    bus.configurations.set(1);
    thread.spawner().spawn(wired(Some(bus)).unwrap());
    service(thread, false);
    for n in 1u32..=33 {
        put(COUNTER, 3 + n.div_ceil(2));
        put(BASE[0] + 0x400, 1);
        handoff::receive(0, &[255, 255], false);
        if n <= 32 {
            put(BASE[1] + 0x400, 1);
            handoff::receive(1, &[], false);
        }
        put(PEND, if n <= 32 { MASK[0] | MASK[1] } else { MASK[0] });
        service(thread, false);
    }
    check_pages(thread, bus, b"hardware.settingsPages\n", expected);
    check_pages(thread, bus, b"hardware.settingsPages 1\n", b"");
    check_pages(thread, bus, b"hardware.settingsPages\n", expected);
    let before = query(thread, bus);
    assert_eq!(
        [before[7], before[18], before[48], before[62]],
        [33, 32, 33, 32]
    );
    assert_eq!(live().passes, 1);
    let frozen = id == 35;
    let delayed = id == 36;
    if !frozen {
        put(COUNTER, 34);
        put(EVENT, 1);
        if id == 34 {
            fire();
            service(thread, false);
        }
    }
    for seconds in [2, 48] {
        if !frozen {
            put(COUNTER, 20 + seconds * 32768);
        }
        if id == 34 {
            fire();
            service(thread, false);
        }
        let snapshot = query(thread, bus);
        assert_eq!([snapshot[7], snapshot[18]], [33, 32]);
        assert_eq!([snapshot[14], snapshot[25]], [u16::from(!frozen); 2]);
        let expected = if frozen {
            1
        } else {
            2 + u32::from(seconds == 48) + u32::from(id == 34)
        };
        assert_eq!(live().passes, expected);
        assert_eq!(
            live().last_tick,
            if frozen { 1 } else { 20 + seconds * 32768 }
        );
        print(format_args!(
            "silence {id} s {seconds} passes {} tick {} timeouts {} {}",
            live().passes,
            live().last_tick,
            snapshot[14],
            snapshot[25]
        ));
        if delayed && seconds == 2 {
            fire();
            service(thread, false);
            assert_eq!(get(CC), live().counter + 33);
            assert_eq!(get(SET), CC0);
        }
    }
    print(format_args!("alarm {id} passed USB silence"));
    passed()
}
