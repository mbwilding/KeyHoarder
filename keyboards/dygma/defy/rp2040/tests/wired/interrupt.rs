use super::*;

struct Cut {
    exchange: usize,
    prefix: usize,
    cut: bool,
    stale: Vec<u8>,
}

struct Interrupted<'a>(Socket<'a>, &'a mut Cut, bool);

impl Spi for Interrupted<'_> {
    fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
        let Self(socket, cut, inject) = self;
        if *inject && !cut.cut {
            if cut.exchange == 0 {
                assert!(cut.prefix <= bytes.len());
                if cut.prefix != 0 {
                    socket.transfer(bytes, cut.prefix)?;
                }
                cut.stale = socket.0.controller.response(socket.1).to_vec();
                cut.cut = true;
                return Err(Error::Truncated);
            }
            cut.exchange -= 1;
        }
        socket.exchange(bytes)?;
        if !cut.stale.is_empty() {
            bytes.fill(255);
            let n = bytes.len().min(cut.stale.len());
            bytes[..n].copy_from_slice(&cut.stale[..n]);
            cut.stale.clear();
        }
        Ok(())
    }
}

fn trial(active: usize, target: usize, release: bool, exchange: usize, prefix: usize) {
    let mut n = neuron();
    let sides = [Side::Left, Side::Right];
    let mut halves = sides.map(Half::new);
    let mut cut = Cut {
        exchange,
        prefix,
        cut: false,
        stale: Vec::new(),
    };
    let edge = if release { 125 } else { 55 };
    let resume = edge + 220;
    let mut errors = 0;
    for t in 0..resume + 145 {
        let held = (50..if release { 120 } else { resume + 75 }).contains(&t)
            || (resume + 100..resume + 120).contains(&t);
        let now = (u32::MAX - 140).wrapping_add(t);
        n.controller.tick(now);
        n.keyboard.tick(now);
        n.keyboard
            .scan_rows(n.controller.matrix().rows(), || {}, |_| {});
        n.display.set_layer(n.keyboard.top_layer());
        for i in [active, 1 - active] {
            let port = [Port::One, Port::Two][i];
            let mut rows = [0; 5];
            rows[0] = u8::from(i == active && held);
            let mut socket = Socket(&mut n, port, now);
            let result = if i == target {
                if t > edge && t < resume {
                    continue;
                }
                if t == resume {
                    halves[i] = Half::new(sides[i]);
                }
                let local = if t >= resume { t - resume } else { t };
                halves[i].scan(&mut Interrupted(socket, &mut cut, t == edge), local, rows)
            } else {
                halves[i].scan(&mut socket, t, rows)
            };
            if result.is_err() {
                assert!(
                    i == target && (t == edge || t == resume),
                    "unexpected error {result:?} at {t}"
                );
                errors += 1;
            }
        }
        if t == edge {
            assert!(cut.cut, "exchange {exchange} missing");
        }
        if t == edge + 60 || [65, 90, 115, 140].iter().any(|offset| t == resume + offset) {
            let on = held && (t >= resume || target != active);
            assert_eq!(
                n.keyboard.top_layer(),
                on as u8,
                "at {t} active {active} target {target} exchange {exchange} prefix {prefix}"
            );
            let mut rows = [0; 5];
            rows[0] = (on as u16) << (15 * active);
            assert_eq!(n.controller.matrix().rows(), rows);
            for (i, h) in halves.iter().enumerate() {
                if t < resume && i == target {
                    continue;
                }
                assert!(h.online());
                assert_eq!(h.lights().layer(), Some(on as u8));
                assert_eq!(
                    h.lights().rgbw(0),
                    if on { [0, 255, 0, 0] } else { [255, 0, 0, 0] }
                );
                assert_eq!(
                    h.lights().rgbw(35),
                    if on { [0, 127, 0, 0] } else { [127, 0, 0, 0] }
                );
            }
        }
    }
    assert!((1..=2).contains(&errors));
    assert!(cut.stale.is_empty());
}

#[test]
fn reset_between_any_two_bytes_on_either_layer_edge() {
    let mut cases = 0;
    for active in 0..2 {
        for target in 0..2 {
            let lengths: &[usize] = if target == active {
                &[2, 2, 34, 2, 2, 2, 34]
            } else {
                &[2, 2, 2, 34]
            };
            for release in [false, true] {
                for (exchange, &len) in lengths.iter().enumerate() {
                    for prefix in 0..=len {
                        trial(active, target, release, exchange, prefix);
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 516);
}
