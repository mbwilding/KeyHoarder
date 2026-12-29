use config_client::{Client, Transport};
use config_protocol::{Event, Request, Response, key_bit};
use keyboards::Keyboard;
use neuron_inspect::Result;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Coverage {
    held: u128,
    released: u128,
    ready: bool,
}

impl Coverage {
    fn sample(&mut self, keys: u128, expected: u128) -> Result<()> {
        if keys & !expected != 0 {
            return Err("activity outside the physical layout".into());
        }
        if !self.ready {
            self.ready = keys == 0;
            return Ok(());
        }
        self.released |= self.held & !keys;
        self.held = keys;
        Ok(())
    }

    fn missing(&self, target: u128) -> u128 {
        target & (!self.released | self.held)
    }

    fn off_target(&self, target: u128) -> u128 {
        self.released & !target & !self.held
    }

    fn complete(&self, target: u128) -> bool {
        self.ready && self.held == 0 && self.missing(target) == 0
    }
}

fn positions(board: &Keyboard) -> Result<u128> {
    let mut mask = [0; config_protocol::KEY_BYTES];
    for key in board.keys {
        let (byte, bit) = key_bit(board.rows, board.columns, board.index(key))
            .ok_or("key outside the live matrix")?;
        mask[byte] |= bit;
    }
    Ok(u128::from_le_bytes(mask))
}

fn watch(client: &mut Client<impl Transport>, on: bool) -> Result<()> {
    client.call(&Request::WatchKeys { on }, |r| match r {
        Response::Done => Some(()),
        _ => None,
    })?;
    Ok(())
}

pub(super) fn run(client: &mut Client<impl Transport>, remaining: Option<u128>) -> Result<()> {
    let device = client.describe()?;
    let board = keyboards::find(&device.vendor, &device.model).ok_or("unknown keyboard")?;
    if (board.rows, board.columns) != (device.rows, device.columns) {
        return Err("matrix does not match the keyboard manifest".into());
    }
    let expected = positions(board)?;
    let target = remaining.unwrap_or(expected);
    if target == 0 || target & !expected != 0 {
        return Err("remaining mask must select physical keys on this keyboard".into());
    }
    println!(
        "{}: release all keys. Key actions still reach the active window.",
        board.name
    );
    client.events.clear();
    let result = watch(client, true).and_then(|_| check(client, expected, target));
    let stopped = watch(client, false);
    result.and(stopped)
}

fn check(client: &mut Client<impl Transport>, expected: u128, target: u128) -> Result<()> {
    let mut coverage = Coverage::default();
    let mut start = None;
    let deadline = Instant::now() + Duration::from_secs(180);
    let total = target.count_ones();
    let mut report = deadline;
    loop {
        for event in client.events.drain(..) {
            let Event::Keys(bytes) = event else { continue };
            let was_ready = coverage.ready;
            let last = (coverage.released & target).count_ones();
            coverage.sample(u128::from_le_bytes(bytes), expected)?;
            if !was_ready && coverage.ready {
                println!(
                    "Ready. Tap and release each of the {total} switches within three minutes."
                );
                start = Some(Instant::now());
            }
            if coverage.held != 0
                && let Some(idle) = start.take()
            {
                println!(
                    "First press after {} ms with no held keys",
                    idle.elapsed().as_millis()
                );
            }
            let count = (coverage.released & target).count_ones();
            report = (Instant::now() + Duration::from_secs(5)).min(deadline);
            if count != last && count / 10 > last / 10 {
                println!("{count}/{total} released");
            }
        }
        if coverage.complete(target) {
            println!("All {total} switches pressed and released. None held.");
            return Ok(());
        }
        let now = Instant::now();
        if now >= report {
            let missing = coverage.missing(target);
            println!(
                "{} of {total} outstanding, {} held",
                missing.count_ones(),
                coverage.held.count_ones()
            );
            if missing != 0 {
                println!("Resume on this board with --remaining {missing:x}");
                let extra = coverage.off_target(target);
                if extra != 0 {
                    println!("Other released positions outside the requested set: {extra:x}");
                }
            }
            report = deadline;
        }
        if now >= deadline {
            let missing = coverage.missing(target) | coverage.held;
            for bit in 0..u128::BITS {
                if missing & (1 << bit) != 0 {
                    println!(
                        "Unchecked or held at matrix row {}, column {} (zero based)",
                        bit / 16,
                        bit % 16
                    );
                }
            }
            return Err("switch check incomplete".into());
        }
        client.listen(report.saturating_duration_since(now))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_an_empty_baseline_and_a_final_release() {
        let mut check = Coverage::default();
        for keys in [1, 0, 2, 2, 0, 3, 1] {
            check.sample(keys, 3).unwrap();
            assert!(!check.complete(3));
        }
        assert_eq!(check.released, 2);
        assert_eq!(check.off_target(1), 2);
        assert_eq!(check.off_target(3), 0);
        assert_eq!(check.missing(3), 1);
        assert!(!check.complete(2));
        check.sample(0, 3).unwrap();
        assert!(check.complete(3));
        assert!(check.complete(1));
        check.sample(1, 3).unwrap();
        assert!(!check.complete(3));
        assert!(check.sample(4, 3).is_err());
    }

    #[test]
    fn physical_switches_only_with_sixteen_bit_wire_rows() {
        for (board, count) in [
            (keyboards::DYGMA_DEFY, 70),
            (keyboards::ZSA_VOYAGER_CLASSIC, 52),
        ] {
            let mask = positions(&board).unwrap();
            assert_eq!(mask.count_ones(), count);
            let mut check = Coverage::default();
            check.sample(0, mask).unwrap();
            for key in board.keys {
                check
                    .sample(1 << (key.row * 16 + key.column), mask)
                    .unwrap();
                check.sample(0, mask).unwrap();
            }
            assert!(check.complete(mask));
        }
    }
}
