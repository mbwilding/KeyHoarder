// Included only by the private QEMU copy of embassy-nrf 0.11.0.
static mut REGISTERS: [u32; 1024] = [0; 1024];
static INPUT: critical_section::Mutex<core::cell::Cell<&'static [u8]>> =
    critical_section::Mutex::new(core::cell::Cell::new(&[]));

fn probe_regs() -> pac::usbd::Usbd {
    // One simulated controller owns this aligned register bank for the entire replay.
    unsafe { pac::usbd::Usbd::from_ptr((&raw mut REGISTERS).cast()) }
}

fn probe_endpoint() -> Endpoint<'static, Out> {
    let regs = probe_regs();
    regs.epouten().write(|w| w.0 = 2);
    Endpoint::new(
        regs,
        EndpointInfo {
            addr: EndpointAddress::from_parts(1, Direction::Out),
            ep_type: EndpointType::Bulk,
            max_packet_size: 64,
            interval_ms: 0,
        },
    )
}

fn stage(bytes: &'static [u8]) {
    use crate::interrupt::typelevel::Handler;
    let r = probe_regs();
    assert_eq!(READY_ENDPOINTS.load(Ordering::Acquire), 0);
    critical_section::with(|cs| INPUT.borrow(cs).set(bytes));
    r.size().epout(1).write(|w| w.0 = bytes.len() as u32);
    r.events_endepout(1).write_value(1);
    r.epdatastatus().write(|w| w.0 = 1 << 17);
    r.events_epdata().write_value(1);
    // The private handler uses this bank with no physical interrupt enabled.
    unsafe { InterruptHandler::<crate::peripherals::USBD>::on_interrupt() };
    assert_eq!(r.events_epdata().read(), 0);
    assert_eq!(READY_ENDPOINTS.load(Ordering::Acquire), 1 << 17);
    r.epdatastatus().write(|w| w.0 = 0);
}

fn complete_packet(r: pac::usbd::Usbd, i: usize, buf: &mut [u8]) {
    let bytes = critical_section::with(|cs| INPUT.borrow(cs).get());
    assert_eq!(i, 1);
    assert_eq!(r.events_endepout(i).read(), 0);
    assert_eq!(r.epout(i).maxcnt().read().0 as usize, bytes.len());
    assert_eq!(r.epout(i).ptr().read(), buf.as_ptr() as u32);
    buf[..bytes.len()].copy_from_slice(bytes);
    r.events_endepout(i).write_value(1);
}

fn check_rearm() {
    let r = probe_regs();
    assert_eq!(r.size().epout(1).read().0, 0);
    assert_eq!(r.events_endepout(1).read(), 0);
    assert_eq!(READY_ENDPOINTS.load(Ordering::Acquire), 0);
}

/// Inject a single bulk OUT packet into the simulated controller.
pub async fn probe_read(input: &'static [u8], buf: &mut [u8]) {
    use driver::EndpointOut;
    let mut ep = probe_endpoint();
    stage(input);
    assert_eq!(ep.read(buf).await, Ok(input.len()));
    assert_eq!(&buf[..input.len()], input);
    check_rearm();
}

/// Check pending reads, empty packets, overflow and disabled endpoints.
pub fn probe_start() {
    use core::{
        pin::pin,
        task::{Context, Waker},
    };
    use driver::EndpointOut;
    let mut cx = Context::from_waker(Waker::noop());
    let mut ep = probe_endpoint();
    let mut bytes = [0; 64];
    {
        let mut f = pin!(ep.read(&mut bytes));
        assert!(f.as_mut().poll(&mut cx).is_pending());
        stage(&[42; 64]);
        assert_eq!(f.as_mut().poll(&mut cx), Poll::Ready(Ok(64)));
    }
    check_rearm();
    assert_eq!(bytes, [42; 64]);
    assert_eq!(
        pin!(probe_read(&[], &mut bytes)).poll(&mut cx),
        Poll::Ready(())
    );
    stage(&[7; 17]);
    assert_eq!(
        pin!(ep.read(&mut bytes[..16])).poll(&mut cx),
        Poll::Ready(Err(EndpointError::BufferOverflow))
    );
    let r = probe_regs();
    assert_eq!(r.size().epout(1).read().0, 17);
    r.epouten().write(|w| w.0 = 0);
    assert_eq!(
        pin!(ep.read(&mut bytes)).poll(&mut cx),
        Poll::Ready(Err(EndpointError::Disabled))
    );
    assert_eq!(r.events_endepout(1).read(), 1);
}
