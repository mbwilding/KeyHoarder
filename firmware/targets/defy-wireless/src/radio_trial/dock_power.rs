fn dock_vbus(direct: impl FnOnce() -> bool) -> Result<bool, u32> {
    let mut enabled = 0u8;
    unsafe { svc::<0x12>(output(&mut enabled), 0, 0, 0)? };
    if enabled == 0 {
        return Ok(direct());
    }
    let mut status = 0u32;
    unsafe { svc::<0x50>(output(&mut status), 0, 0, 0)? };
    Ok(status & 1 != 0)
}
