use defy_core::{
    battery::Battery,
    wired::{BATTERY_LEVEL, BATTERY_STATUS},
};
use defy_protocol::{
    Error, Packet, SLOT_SIZE, Side,
    rf::{self, Incoming, QUEUE_CAPACITY},
};
use heapless::Deque;

pub(super) fn apply(side: Side, battery: &mut Battery, packet: Packet<'_>) -> Result<(), Error> {
    match (packet.command, packet.payload) {
        (BATTERY_LEVEL, [level] | [level, _, _]) => battery.level_sample(*level),
        (BATTERY_STATUS, [status]) => battery.status_sample(side, *status),
        _ => return Err(Error::InvalidLength),
    }
    Ok(())
}

pub(super) fn drain(
    rx: &mut Deque<[u8; SLOT_SIZE], QUEUE_CAPACITY>,
    side: Side,
    battery: &mut Battery,
    limit: usize,
) -> usize {
    const MAX_EXTRA: usize = 15;
    let mut count = 0;
    while count < limit.min(MAX_EXTRA) {
        let Some(Ok(p)) = rx.front().map(Packet::from_spi_slot) else {
            break;
        };
        if rf::incoming(side, p) == Incoming::Reconnect || apply(side, battery, p).is_err() {
            break;
        }
        rx.pop_front();
        count += 1;
    }
    count
}
