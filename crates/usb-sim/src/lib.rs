use embassy_usb::driver::{
    Bus, ControlPipe, Direction, Driver, Endpoint, EndpointAddress, EndpointAllocError,
    EndpointError, EndpointIn, EndpointInfo, EndpointOut, EndpointType, Event, Unsupported,
};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    future::poll_fn,
    pin::Pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};
use usb_composite::vbus::{EnableGuard, PowerEvents, PowerStatus};

enum Request {
    Event(Event),
    Setup([u8; 8], Vec<u8>),
}

#[derive(Default)]
struct Channel {
    enabled: bool,
    stalled: bool,
    in_capacity: Option<usize>,
    packets: VecDeque<Vec<u8>>,
}

#[derive(Default)]
struct State {
    live: PowerStatus,
    detector: PowerStatus,
    pending: PowerEvents,
    on_accept: VecDeque<fn(&Io)>,
    enables: usize,
    immediate: usize,
    guard: EnableGuard,
    pullup_removed: AtomicBool,
    peripheral_ready: bool,
    pullup: bool,
    powered_writes: usize,
    pullup_writes: usize,
    loss_before_pullup: Option<bool>,
    loss_on_recheck: bool,
    pulse_on_poll: bool,
    reconnect_on_poll: bool,
    power_available: bool,
    control_packets: Option<usize>,
    requests: VecDeque<Request>,
    replies: VecDeque<Result<Vec<u8>, ()>>,
    channels: HashMap<u8, Channel>,
    suspended: bool,
    wake_attempts: usize,
    wake_unsupported: bool,
    wake_waits_for_reset: bool,
}

impl State {
    fn live_power(&self) -> PowerStatus {
        if self.pending.removed {
            PowerStatus::default()
        } else {
            self.live
        }
    }
}

// Tests poll the device explicitly after each host action.
#[derive(Clone, Default)]
pub struct Io(Rc<RefCell<State>>, Rc<AtomicBool>);

impl Io {
    pub fn wake_attempts(&self) -> usize {
        self.0.borrow().wake_attempts
    }

    pub fn reject_wake(&self) {
        self.0.borrow_mut().wake_unsupported = true;
    }

    pub fn hold_wake_until_reset(&self) {
        self.0.borrow_mut().wake_waits_for_reset = true;
    }

    pub fn wake_waiting(&self) -> bool {
        self.0.borrow().wake_waits_for_reset
    }

    pub fn removed(&self) -> &AtomicBool {
        &self.1
    }

    pub fn pulse(&self) {
        assert!(self.vbus());
        self.set_vbus(false);
        self.1.store(true, Ordering::Relaxed);
        self.set_vbus(true);
    }

    pub fn pulse_on_poll(&self) {
        self.0.borrow_mut().pulse_on_poll = true;
    }

    pub fn reconnect_on_poll(&self) {
        assert!(!self.vbus() || self.0.borrow().loss_before_pullup == Some(false));
        self.0.borrow_mut().reconnect_on_poll = true;
    }

    pub fn set_vbus(&self, present: bool) {
        let mut state = self.0.borrow_mut();
        state.live = PowerStatus::new(present, present);
        state.peripheral_ready = present;
        state.detector = state.live;
    }

    pub fn power_irq(&self, flags: PowerEvents, present: bool, output_ready: bool) {
        self.defer_power(flags, present, output_ready);
        self.deliver_power();
    }

    pub fn queue_accept_hook(&self, hook: fn(&Io)) {
        self.0.borrow_mut().on_accept.push_back(hook);
    }

    pub fn pending_power(&self) -> PowerEvents {
        self.0.borrow().pending
    }

    pub fn defer_power(&self, flags: PowerEvents, present: bool, output_ready: bool) {
        let mut state = self.0.borrow_mut();
        state.live = PowerStatus::new(present, output_ready);
        state.pending.removed |= flags.removed;
        state.pending.detected |= flags.detected;
        state.pending.ready |= flags.ready;
    }

    pub fn deliver_power(&self) {
        let mut state = self.0.borrow_mut();
        let flags = std::mem::take(&mut state.pending);
        let status = flags.handle(
            self.removed(),
            |seen| {
                if seen.removed {
                    state.pullup_removed.store(true, Ordering::Relaxed);
                }
            },
            || state.live,
        );
        if let Some(status) = status {
            state.detector = status;
        }
    }

    pub fn immediate_enables(&self, count: usize) {
        self.0.borrow_mut().immediate = count;
    }

    pub fn enables(&self) -> usize {
        self.0.borrow().enables
    }

    pub fn peripheral_ready(&self) {
        self.0.borrow_mut().peripheral_ready = true;
    }

    pub fn pullup(&self) -> bool {
        self.0.borrow().pullup
    }

    pub fn lose_power_before_pullup(&self, reconnect: bool) {
        self.0.borrow_mut().loss_before_pullup = Some(reconnect);
    }

    pub fn lose_power_on_recheck(&self) {
        self.0.borrow_mut().loss_on_recheck = true;
    }

    pub fn pullup_writes(&self) -> usize {
        self.0.borrow().pullup_writes
    }

    pub fn powered_writes(&self) -> usize {
        self.0.borrow().powered_writes
    }

    fn reset_endpoints(&self) {
        let mut state = self.0.borrow_mut();
        state.suspended = false;
        for channel in state.channels.values_mut() {
            *channel = Channel::default();
        }
    }

    pub fn vbus(&self) -> bool {
        self.0.borrow().live.present
    }

    pub fn power_available(&self) -> bool {
        self.0.borrow().power_available
    }

    pub fn event(&self, event: Event) {
        assert!(self.pullup());
        assert!(!matches!(event, Event::PowerDetected | Event::PowerRemoved));
        self.0
            .borrow_mut()
            .requests
            .push_back(Request::Event(event));
    }

    pub fn setup(&self, setup: [u8; 8], payload: &[u8]) {
        assert!(self.pullup());
        self.0
            .borrow_mut()
            .requests
            .push_back(Request::Setup(setup, payload.to_vec()));
    }

    pub fn allow_control_packets(&self, count: usize) {
        self.0.borrow_mut().control_packets = Some(count);
    }

    pub fn control_paused(&self) -> bool {
        let state = self.0.borrow();
        state.control_packets == Some(0) && state.requests.is_empty()
    }

    pub fn control(&self) -> Option<Result<Vec<u8>, ()>> {
        self.0.borrow_mut().replies.pop_front()
    }

    pub fn send(&self, addr: u8, data: &[u8]) {
        assert!(EndpointAddress::from(addr).is_out());
        let mut state = self.0.borrow_mut();
        assert!(state.live.present);
        let channel = state.channels.get_mut(&addr).unwrap();
        assert!(channel.enabled && !channel.stalled);
        channel.packets.push_back(data.to_vec());
    }

    pub fn recv(&self, addr: u8) -> Option<Vec<u8>> {
        assert!(EndpointAddress::from(addr).is_in());
        self.0
            .borrow_mut()
            .channels
            .get_mut(&addr)
            .unwrap()
            .packets
            .pop_front()
    }

    pub fn limit_in(&self, addr: u8, capacity: usize) {
        assert!(EndpointAddress::from(addr).is_in());
        self.0
            .borrow_mut()
            .channels
            .get_mut(&addr)
            .unwrap()
            .in_capacity = Some(capacity);
    }
}

#[derive(Default)]
pub struct MockDriver(Io);

impl MockDriver {
    pub fn io(&self) -> Io {
        self.0.clone()
    }

    fn allocate(
        &self,
        direction: Direction,
        ep_type: EndpointType,
        addr: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<MockEndpoint, EndpointAllocError> {
        let mut state = self.0.0.borrow_mut();
        let addr = (1..=15)
            .map(|index| EndpointAddress::from_parts(index, direction))
            .find(|candidate| {
                addr.is_none_or(|a| a == *candidate)
                    && !state.channels.contains_key(&u8::from(*candidate))
            })
            .ok_or(EndpointAllocError)?;
        state.channels.insert(addr.into(), Channel::default());
        Ok(MockEndpoint {
            io: self.io(),
            info: EndpointInfo {
                addr,
                ep_type,
                max_packet_size,
                interval_ms,
            },
        })
    }
}

impl<'a> Driver<'a> for MockDriver {
    type EndpointOut = MockEndpoint;
    type EndpointIn = MockEndpoint;
    type Bus = Io;
    type ControlPipe = MockControl;

    fn alloc_endpoint_out(
        &mut self,
        kind: EndpointType,
        addr: Option<EndpointAddress>,
        size: u16,
        interval: u8,
    ) -> Result<MockEndpoint, EndpointAllocError> {
        self.allocate(Direction::Out, kind, addr, size, interval)
    }

    fn alloc_endpoint_in(
        &mut self,
        kind: EndpointType,
        addr: Option<EndpointAddress>,
        size: u16,
        interval: u8,
    ) -> Result<MockEndpoint, EndpointAllocError> {
        self.allocate(Direction::In, kind, addr, size, interval)
    }

    fn start(self, size: u16) -> (Io, MockControl) {
        (
            self.io(),
            MockControl {
                io: self.0,
                size: size.into(),
                data: Vec::new(),
            },
        )
    }
}

impl Bus for Io {
    async fn enable(&mut self) {
        {
            let mut state = self.0.borrow_mut();
            state.enables += 1;
            if state.immediate > 0 {
                state.immediate -= 1;
                state.peripheral_ready = true;
            }
        }
        poll_fn(|_| {
            if self.0.borrow().peripheral_ready {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
        if self.0.borrow().guard.retrying() {
            embassy_futures::yield_now().await;
        }
        let regulator_ok = poll_fn(|_| {
            let mut state = self.0.borrow_mut();
            if !state.detector.ready && state.detector.present {
                return Poll::Pending;
            }
            let regulator_ok = state.detector.ready;
            if std::mem::take(&mut state.loss_on_recheck) {
                assert!(regulator_ok);
                state.live = PowerStatus::default();
                state.detector = state.live;
            }
            Poll::Ready(regulator_ok)
        })
        .await;
        self.0
            .borrow()
            .pullup_removed
            .store(false, Ordering::Relaxed);
        let result = poll_fn(|_| {
            let state = self.0.borrow();
            state
                .guard
                .poll_finish(regulator_ok, &state.pullup_removed, || state.live_power())
        })
        .await;
        if result.is_ok() {
            let mut state = self.0.borrow_mut();
            if let Some(reconnect) = state.loss_before_pullup.take() {
                drop(state);
                self.power_irq(
                    PowerEvents {
                        removed: true,
                        detected: reconnect,
                        ready: false,
                    },
                    reconnect,
                    false,
                );
                state = self.0.borrow_mut();
            }
            state.pullup_writes += 1;
            state.pullup = true;
            if state.live.ready {
                state.powered_writes += 1;
            }
        }
    }

    async fn disable(&mut self) {
        self.reset_endpoints();
        let mut state = self.0.borrow_mut();
        state.pullup = false;
        state.peripheral_ready = false;
    }

    async fn poll(&mut self) -> Event {
        let event = poll_fn(|_| {
            if std::mem::take(&mut self.0.borrow_mut().pulse_on_poll) {
                self.pulse();
            }
            if std::mem::take(&mut self.0.borrow_mut().reconnect_on_poll) {
                self.power_irq(
                    PowerEvents {
                        removed: false,
                        detected: true,
                        ready: true,
                    },
                    true,
                    true,
                );
            }
            let mut state = self.0.borrow_mut();
            if let Some(Request::Event(event)) = state.requests.front() {
                let event = *event;
                state.requests.pop_front();
                Poll::Ready(event)
            } else if state
                .guard
                .bus_present(state.detector.present, &state.pullup_removed, || {
                    state.live_power()
                })
                != state.power_available
            {
                state.power_available = !state.power_available;
                Poll::Ready(if state.power_available {
                    Event::PowerDetected
                } else {
                    Event::PowerRemoved
                })
            } else {
                Poll::Pending
            }
        })
        .await;
        match event {
            Event::Reset => self.reset_endpoints(),
            Event::Suspend => self.0.borrow_mut().suspended = true,
            Event::Resume => self.0.borrow_mut().suspended = false,
            _ => {}
        }
        event
    }

    fn endpoint_set_enabled(&mut self, addr: EndpointAddress, enabled: bool) {
        let mut state = self.0.borrow_mut();
        let channel = state.channels.get_mut(&u8::from(addr)).unwrap();
        channel.enabled = enabled;
        if !enabled {
            channel.packets.clear();
        }
    }

    fn endpoint_set_stalled(&mut self, addr: EndpointAddress, stalled: bool) {
        self.0
            .borrow_mut()
            .channels
            .get_mut(&u8::from(addr))
            .unwrap()
            .stalled = stalled;
    }

    fn endpoint_is_stalled(&mut self, addr: EndpointAddress) -> bool {
        self.0.borrow().channels[&u8::from(addr)].stalled
    }

    async fn remote_wakeup(&mut self) -> Result<(), Unsupported> {
        {
            let mut state = self.0.borrow_mut();
            assert!(state.suspended && state.pullup && state.live.present);
            state.wake_attempts += 1;
            if state.wake_unsupported {
                return Err(Unsupported);
            }
        }
        poll_fn(|_| {
            let mut state = self.0.borrow_mut();
            if state.wake_waits_for_reset
                && !matches!(state.requests.front(), Some(Request::Event(Event::Reset)))
            {
                return Poll::Pending;
            }
            state.wake_waits_for_reset = false;
            state.suspended = false;
            Poll::Ready(Ok(()))
        })
        .await
    }
}

pub struct MockControl {
    io: Io,
    size: usize,
    data: Vec<u8>,
}

impl MockControl {
    async fn wait_packet(&mut self) -> Result<(), EndpointError> {
        poll_fn(|_| {
            let mut state = self.io.0.borrow_mut();
            if let Some(left) = state.control_packets.as_mut() {
                if *left > 0 {
                    *left -= 1;
                } else if matches!(
                    state.requests.front(),
                    Some(Request::Event(Event::Reset) | Request::Setup(..))
                ) {
                    state.control_packets = None;
                    self.data.clear();
                    return Poll::Ready(Err(EndpointError::Disabled));
                } else {
                    return Poll::Pending;
                }
            }
            Poll::Ready(Ok(()))
        })
        .await
    }
}

impl ControlPipe for MockControl {
    fn max_packet_size(&self) -> usize {
        self.size
    }

    async fn setup(&mut self) -> [u8; 8] {
        poll_fn(|_| {
            let mut state = self.io.0.borrow_mut();
            if let Some(Request::Setup(setup, payload)) = state.requests.front_mut() {
                self.data = std::mem::take(payload);
                let setup = *setup;
                state.requests.pop_front();
                Poll::Ready(setup)
            } else {
                Poll::Pending
            }
        })
        .await
    }

    async fn data_out(&mut self, buf: &mut [u8], _: bool, _: bool) -> Result<usize, EndpointError> {
        self.wait_packet().await?;
        let len = self.data.len().min(buf.len());
        buf[..len].copy_from_slice(&self.data[..len]);
        self.data.drain(..len);
        Ok(len)
    }

    async fn data_in(&mut self, data: &[u8], _: bool, last: bool) -> Result<(), EndpointError> {
        assert!(data.len() <= self.size);
        self.wait_packet().await?;
        self.data.extend_from_slice(data);
        if last {
            self.io
                .0
                .borrow_mut()
                .replies
                .push_back(Ok(std::mem::take(&mut self.data)));
        }
        Ok(())
    }

    async fn accept(&mut self) {
        let hook = self.io.0.borrow_mut().on_accept.pop_front();
        if let Some(hook) = hook {
            hook(&self.io);
        }
        self.io.0.borrow_mut().replies.push_back(Ok(Vec::new()));
    }

    async fn reject(&mut self) {
        self.io.0.borrow_mut().replies.push_back(Err(()));
    }

    async fn accept_set_address(&mut self, _: u8) {
        self.accept().await;
    }
}

pub struct MockEndpoint {
    io: Io,
    info: EndpointInfo,
}

impl Endpoint for MockEndpoint {
    fn info(&self) -> &EndpointInfo {
        &self.info
    }

    async fn wait_enabled(&mut self) {
        poll_fn(|_| {
            let state = self.io.0.borrow();
            if state.channels[&u8::from(self.info.addr)].enabled {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

impl MockEndpoint {
    async fn transfer<T>(
        &self,
        mut f: impl FnMut(&mut VecDeque<Vec<u8>>) -> Poll<Result<T, EndpointError>>,
    ) -> Result<T, EndpointError> {
        poll_fn(|_| {
            let mut state = self.io.0.borrow_mut();
            if state.suspended || !state.live.present {
                return Poll::Pending;
            }
            let channel = state.channels.get_mut(&u8::from(self.info.addr)).unwrap();
            if !channel.enabled {
                Poll::Ready(Err(EndpointError::Disabled))
            } else if channel.stalled
                || channel
                    .in_capacity
                    .is_some_and(|n| channel.packets.len() >= n)
            {
                Poll::Pending
            } else {
                f(&mut channel.packets)
            }
        })
        .await
    }
}

impl EndpointIn for MockEndpoint {
    async fn write(&mut self, data: &[u8]) -> Result<(), EndpointError> {
        if data.len() > usize::from(self.info.max_packet_size) {
            return Err(EndpointError::BufferOverflow);
        }
        self.transfer(|packets| {
            packets.push_back(data.to_vec());
            Poll::Ready(Ok(()))
        })
        .await
    }
}

impl EndpointOut for MockEndpoint {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, EndpointError> {
        self.transfer(|packets| {
            let Some(packet) = packets.pop_front() else {
                return Poll::Pending;
            };
            if packet.len() > buf.len() || packet.len() > usize::from(self.info.max_packet_size) {
                return Poll::Ready(Err(EndpointError::BufferOverflow));
            }
            buf[..packet.len()].copy_from_slice(&packet);
            Poll::Ready(Ok(packet.len()))
        })
        .await
    }
}

impl usb_composite::SessionPower for Io {
    fn begin_session(&self) -> bool {
        self.deliver_power();
        self.removed().store(false, Ordering::Relaxed);
        self.0.borrow().live_power().present
    }

    fn take_removal(&self) -> bool {
        let pending = self.0.borrow().pending.removed;
        self.removed().swap(false, Ordering::Relaxed) || pending
    }
}

#[derive(Default)]
pub struct Ready(pub AtomicBool);

impl Wake for Ready {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn drain(mut task: Pin<&mut impl Future>) {
    let ready = Arc::new(Ready::default());
    let waker = Waker::from(ready.clone());
    let mut cx = Context::from_waker(&waker);
    for _ in 0..256 {
        assert!(task.as_mut().poll(&mut cx).is_pending());
        if !ready.0.swap(false, Ordering::Relaxed) {
            return;
        }
    }
    panic!("executor did not quiesce");
}
