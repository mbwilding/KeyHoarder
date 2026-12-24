unsafe fn svc<const ID: u8>(mut a: u32, b: u32, c: u32, d: u32) -> Result<(), u32> {
    unsafe {
        asm!("svc {id}", id = const ID,
            inout("r0") a, inlateout("r1") b => _, inlateout("r2") c => _, inlateout("r3") d => _,
            lateout("r12") _);
    }
    if a == 0 { Ok(()) } else { Err(a) }
}

fn output<T>(value: &mut T) -> u32 {
    ptr::from_mut(value) as u32
}

fn require_disabled() -> Result<(), Failure> {
    let mut enabled = 1u8;
    unsafe { svc::<0x12>(output(&mut enabled), 0, 0, 0) }.map_err(|e| (Stage::STACK, e, 0x12))?;
    if enabled != 0 {
        return Err((Stage::STACK, 1, 0x12));
    }
    Ok(())
}
