#![no_std]
#![no_main]
use core::arch::asm;
use defy_core::focus::Focus;

fn byte() -> u8 {
    let result: u32;
    unsafe {
        asm!("bkpt 0xab",inout("r0") 7u32 => result, in("r1") 0u32);
    }
    result as u8
}

fn send(data: &[u8]) {
    let mut block = [0u8; 65];
    block[..data.len()].copy_from_slice(data);
    unsafe {
        asm!("bkpt 0xab", inout("r0") 4u32=>_,in("r1")block.as_ptr());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn start() -> ! {
    let mut received = 0;
    let mut focus = Focus::default();
    loop {
        let b = byte();
        if b == 0xff {
            exit(0)
        }
        if let Some(mut response) = focus.push_stream(b) {
            loop {
                let packet = response.next_packet(64);
                if packet.is_empty() {
                    break;
                }
                send(packet);
            }
        }
        received += 1;
        if b == b'\n' {
            received = 0;
            while focus.remap_step() {}
        } else if received == 64 {
            send(b"\x06");
            received = 0;
        }
    }
}

fn exit(status: u32) -> ! {
    let args = [0x20026u32, status];
    unsafe { asm!("bkpt 0xab",in("r0")0x20u32,in("r1")args.as_ptr(),options(noreturn)) }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    exit(1)
}
