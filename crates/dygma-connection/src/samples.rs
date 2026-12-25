use dygma_protocol::{
    Error, OwnedPacket, Packet, Side,
    rf::{self, Incoming},
};
use dygma_split_link::{
    battery::Battery,
    wired::{BATTERY_LEVEL, BATTERY_STATUS},
};
use heapless::Deque;

pub fn apply(
    _now_ms: u32,
    side: Side,
    battery: &mut Battery,
    packet: Packet<'_>,
) -> Result<(), Error> {
    match (packet.command, packet.payload) {
        (BATTERY_LEVEL, [level] | [level, _, _]) => battery.level_sample(*level),
        (BATTERY_STATUS, [status]) => battery.status_sample(side, *status),
        _ => return Err(Error::InvalidLength),
    }
    #[cfg(feature = "battery-trace")]
    dygma_split_link::diagnostics::battery::record(side, true, _now_ms, packet);
    Ok(())
}

pub fn drain<const N: usize>(
    now_ms: u32,
    rx: &mut Deque<OwnedPacket, N>,
    side: Side,
    battery: &mut Battery,
    limit: usize,
) -> (usize, bool) {
    const MAX_EXTRA: usize = 15;
    let mut count = 0;
    let mut received_level = false;
    while count < limit.min(MAX_EXTRA) {
        let Some(p) = rx.front().map(OwnedPacket::packet) else {
            break;
        };
        if rf::incoming(side, p) == Incoming::Reconnect || apply(now_ms, side, battery, p).is_err()
        {
            break;
        }
        received_level |= p.command == BATTERY_LEVEL;
        rx.pop_front();
        count += 1;
    }
    (count, received_level)
}
