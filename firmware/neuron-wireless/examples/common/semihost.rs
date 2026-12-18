use core::fmt::{Arguments, Write};

pub(crate) fn print(args: Arguments<'_>) {
    let mut text = heapless::String::<512>::new();
    let _ = writeln!(text, "{args}");
    if text.len() == text.capacity() {
        text.pop();
    }
    text.push('\0').unwrap();
    unsafe { core::arch::asm!("bkpt 0xab", inout("r0") 4u32 => _, in("r1") text.as_ptr()) }
}
