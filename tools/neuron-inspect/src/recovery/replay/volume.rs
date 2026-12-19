use super::*;
use embassy_futures::block_on;
use image::volume::{Ram, Runtime, Volume};

pub(super) fn check_restore(
    initial: &[u8; image::SIZE],
    commands: &[Entry<'_>],
    readbacks: &[Entry<'_>],
    expected: &[u8; image::SIZE],
) -> Result<()> {
    let mut media = Ram::seeded(initial);
    {
        let mut runtime = Runtime::default();
        let (focus, mut volume) = block_on(Volume::open(&mut media, &mut runtime))
            .map_err(|_| "cannot mount initial RAM volume")?;
        for entry in commands {
            write(focus, entry)?;
            if !matches!(
                volume.poll(&mut Input::Live(focus), 0),
                Progress::Wait(_) | Progress::Idle
            ) {
                return Err("unexpected storage request during upload".into());
            }
        }
        command(focus, "led.mode 0")?;
        check(focus, readbacks, "volume live readback", false)?;
        let mut requests = 0;
        for _ in 0..1024 {
            match volume.poll(&mut Input::Live(focus), 1001) {
                Progress::More => (),
                Progress::Submitted(id) => {
                    block_on(volume.service(id, || 1001))
                        .map_err(|_| "RAM volume operation failed")?;
                    requests += 1;
                }
                Progress::Idle => break,
                _ => return Err("RAM volume did not finish saving".into()),
            }
        }
        if volume.poll(&mut Input::Live(focus), 1001) != Progress::Idle
            || requests != if initial == expected { 0 } else { 34 }
        {
            return Err("unexpected RAM volume save sequence".into());
        }
    }
    if &media.0 != expected {
        return Err("RAM volume differs from the expected saved image".into());
    }
    let mut runtime = Runtime::default();
    let (cold, _) = block_on(Volume::open(&mut media, &mut runtime))
        .map_err(|_| "cannot remount saved RAM volume")?;
    check(cold, readbacks, "volume cold readback", true)
}
