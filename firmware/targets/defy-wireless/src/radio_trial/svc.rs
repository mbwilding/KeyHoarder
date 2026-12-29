use mcu_nrf52::svc;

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
