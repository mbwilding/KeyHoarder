#![no_std]
#![no_main]

#[path = "common/semihost.rs"]
mod semihost;

use core::hint::black_box;
use cortex_m::peripheral::{SYST, syst::SystClkSource};
use dygma_connection::samples;
use dygma_protocol::{
    Packet, Side,
    rf::{QUEUE_CAPACITY, side_device},
};
use dygma_split_link::{
    battery::Battery,
    wired::{BATTERY_LEVEL, BATTERY_STATUS},
};
use embassy_nrf as _;
use heapless::Deque;
use semihost::print;

#[cortex_m_rt::entry]
fn main() -> ! {
    let mut timer = cortex_m::Peripherals::take().unwrap().SYST;
    timer.set_clock_source(SystClkSource::Core);
    timer.set_reload(0xffffff);
    timer.clear_current();
    timer.enable_counter();
    let sides = [Side::Left, Side::Right];
    for budget in [0, 1, 3, 7, 15] {
        let mut peak = 0;
        let mut total = 0;
        for start in 0..QUEUE_CAPACITY {
            for command in [BATTERY_LEVEL, BATTERY_STATUS] {
                let mut batteries = [Battery::default(), Battery::default()];
                let mut queues = sides.map(|side| {
                    let mut queue = Deque::<_, QUEUE_CAPACITY>::new();
                    let slot = dygma_protocol::OwnedPacket::try_from(Packet {
                        command,
                        device: side_device(side),
                        more: false,
                        payload: &[1],
                    })
                    .unwrap();
                    for _ in 0..start {
                        queue.push_back(slot).unwrap();
                        queue.pop_front();
                    }
                    for _ in 0..16 {
                        queue.push_back(slot).unwrap();
                    }
                    queue
                });
                let limit = black_box(budget);
                let before = SYST::get_current();
                let mut processed = 0;
                for i in 0..2 {
                    processed += samples::drain(
                        0,
                        black_box(&mut queues[i]),
                        sides[i],
                        &mut batteries[i],
                        limit,
                    )
                    .0;
                }
                black_box(&batteries);
                let elapsed = before.wrapping_sub(SYST::get_current()) & 0xffffff;
                assert_eq!(processed, budget * 2);
                assert!(queues.iter().all(|q| q.len() == 16 - budget));
                peak = peak.max(elapsed);
                total += elapsed;
            }
        }
        print(format_args!(
            "samples extra {budget} average {} peak {peak}",
            total / (2 * QUEUE_CAPACITY as u32)
        ));
    }
    print(format_args!("samples passed"));
    cortex_m::peripheral::SCB::sys_reset()
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    print(format_args!("failed {info}"));
    cortex_m::peripheral::SCB::sys_reset()
}
