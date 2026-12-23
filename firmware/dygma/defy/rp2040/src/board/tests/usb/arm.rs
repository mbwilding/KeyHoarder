use super::*;
use std::{
    env,
    io::{Read, Write},
    process::{Command, Stdio},
};

#[test]
#[ignore = "cargo xtask scanner-budget --monitor builds both ARM scanners first"]
fn paired_arm_scanners() {
    let work = env::var_os("DEFY_SCANNER_WORK").unwrap();
    for (delay, fragment) in REPLIES.into_iter().rev() {
        for (mask, loss, mode) in [
            (3, false, "replace"),
            (3, false, "empty"),
            (0, false, "rf"),
            (0, true, "rf"),
            (1, false, "mixed"),
            (2, false, "mixed"),
            (3, false, "mixed"),
            (3, false, "cold"),
        ] {
            let replace = mode == "replace";
            let cold = mode == "cold";
            let empty = mode == "empty";
            let plug = if cold || empty { 0 } else { 2400 };
            let mixed = mask != 0;
            session(delay, fragment, sleep::idle, |io, rig, poll| {
                let low = usize::from(!loss);
                let mut child = Command::new("uv")
                    .args(["run", "layout/rf_peer.py"])
                    .arg(&work)
                    .args([["0", "1"][low], mode])
                    .env("PYTHONDONTWRITEBYTECODE", "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                let input = child.stdout.as_mut().unwrap();
                let output = child.stdin.as_mut().unwrap();
                let mut buses = [1, 2].map(|pipe| Bus::new(pipe, delay, fragment));
                for bus in &mut buses {
                    if empty {
                        bus.expected_address = 0x8ac81234u32.to_le_bytes();
                    }
                    if cold {
                        bus.expected_address = 0xa12b34cdu32.to_le_bytes();
                        bus.silent_startup = true;
                    }
                }
                if replace {
                    buses[1].busy_roles = 2;
                }
                buses[0].voltage = Some(3850);
                let mut irq = [(); 2].map(|_| interrupts::Interrupts::default());
                let mut reports = Vec::new();
                let mut elapsed = 0;
                let mut wired = 0;
                let mut attached_at = [None; 2];
                let mut resumed_at = [None; 2];
                loop {
                    let mut header = [0; 6];
                    if input.read(&mut header[..1]).unwrap() == 0 {
                        break;
                    }
                    input.read_exact(&mut header[1..]).unwrap();
                    let now = u32::from_le_bytes(header[..4].try_into().unwrap());
                    let side = usize::from(header[4]);
                    let mut response = Vec::new();
                    if side == 2 {
                        assert_eq!(now, elapsed * 1000);
                        if loss && matches!(elapsed, 260 | 380) {
                            buses[usize::from(elapsed == 380)].drop_keys = Some([0; 5]);
                        }
                        if !mixed && matches!(elapsed, 450 | 3600) {
                            rig.connected(0);
                            let battery = rig.events.registration_telemetry();
                            let (levels, mut voltages) = if elapsed == 450 {
                                ([51, 64], [3900, 3850])
                            } else {
                                ([64, 51], [3662; 2])
                            };
                            if elapsed == 3600 {
                                voltages[low] = 3652;
                            }
                            assert_eq!([battery.left.level, battery.right.level], levels.map(Some));
                            for i in 0..2 {
                                assert!(buses[i].read_drained());
                                buses[i].restart(now, &mut irq[i]);
                                buses[i].voltage = Some(voltages[i]);
                                rig.pair.pipe(SIDES[i]).set_online(false);
                            }
                        }
                        if !mixed && matches!(elapsed, 890 | 1190) {
                            let i = usize::from(elapsed == 1190);
                            assert!(buses[i].read_drained());
                            buses[i].restart(now, &mut irq[i]);
                            rig.pair.pipe(SIDES[i]).set_online(false);
                        }
                        if cold && matches!(elapsed, 2200 | 2655) {
                            for i in 0..2 {
                                assert_eq!(buses[i].opens, 0);
                                assert_eq!(buses[i].identity_reads, usize::from(elapsed == 2655));
                                buses[i].restart(now, &mut irq[i]);
                                buses[i].identity = if elapsed == 2200 {
                                    *b"ABCDEX"
                                } else {
                                    *b"ABCDEF"
                                };
                            }
                        }
                        if (empty && elapsed == 2350) || (replace && elapsed == 2550) {
                            for bus in &mut buses {
                                bus.expected_address = 0x8ac81234u32.to_le_bytes();
                            }
                            rig.connected(3);
                            assert!(rig.bridge.request_rf_pairing(
                                dygma_protocol::rf::Address::new(0x8ac81234).unwrap()
                            ));
                        }
                        wired = if empty && (450..900).contains(&elapsed) {
                            0
                        } else if (plug..2800).contains(&elapsed) {
                            mask
                        } else {
                            0
                        };
                        let pins = [wired & 2 != 0, wired & 1 != 0];
                        rig.bridge.tick(elapsed, pins);
                        for i in 0..2 {
                            buses[i].gateway(&mut rig.pair, SIDES[i], now, &mut irq[i]);
                        }
                        rig.step(elapsed, pins);
                        if mixed {
                            for i in 0..2 {
                                if mask & (1 << i) == 0 {
                                    continue;
                                }
                                if rig.bridge.connected(PORTS[i]) == Some(SIDES[i]) {
                                    attached_at[i].get_or_insert(elapsed);
                                } else if elapsed >= 2800
                                    && rig.pair.pipe(SIDES[i]).state() == State::Connected
                                {
                                    resumed_at[i].get_or_insert(elapsed);
                                }
                            }
                        }
                        if mixed && matches!(elapsed, 2399 | 2649 | 3099) {
                            rig.connected(wired);
                        }
                        poll();
                        keyboard_reports(io, elapsed, &mut reports);
                        elapsed += 1;
                    } else if side >= 3 {
                        let i = side - 3;
                        let attached = wired & (1 << i) != 0;
                        if header[5] == 0 {
                            if attached {
                                let mut frame = [255; MAX_TRANSFER];
                                let len = rig.bridge.response(PORTS[i], &mut frame);
                                response = frame[..len].to_vec();
                            } else {
                                response = vec![255; 2];
                            }
                        } else {
                            let mut tx = vec![0; header[5] as usize];
                            input.read_exact(&mut tx).unwrap();
                            if attached {
                                rig.bridge.transfer(PORTS[i], now / 1000, &tx).unwrap();
                            }
                        }
                    } else if header[5] == 0 {
                        assert!(!empty || now >= 2800000, "unpaired radio transfer at {now}");
                        response = buses[side].select(18, now);
                    } else {
                        let mut tx = vec![0; header[5] as usize];
                        input.read_exact(&mut tx).unwrap();
                        buses[side].release(18, now, &tx, &mut irq[side]);
                    }
                    for pin in &mut irq {
                        output
                            .write_all(&pin.pulse.take().unwrap_or(u32::MAX).to_le_bytes())
                            .unwrap();
                    }
                    output.write_all(&[response.len() as u8]).unwrap();
                    output.write_all(&response).unwrap();
                }
                assert!(child.wait().unwrap().success());
                if mixed {
                    assert_eq!(elapsed, 3300);
                    std::eprintln!(
                        "Mixed {delay} mask {mask} mode {mode} cable {attached_at:?} RF {resumed_at:?}"
                    );
                    for i in 0..2 {
                        if mask & (1 << i) != 0 {
                            let window = if empty {
                                0..16
                            } else if cold {
                                208..240
                            } else {
                                2400..2650
                            };
                            assert!(window.contains(&attached_at[i].unwrap()));
                            if replace {
                                assert_eq!(buses[i].opens, 2);
                                assert_eq!(buses[i].disables, 1);
                                assert_eq!(buses[i].busy_roles, 0);
                            }
                            if cold || empty {
                                assert_eq!(buses[i].opens, 1);
                            }
                            assert!((2800..3100).contains(&resumed_at[i].unwrap()));
                        }
                    }
                    super::mixed::check(&reports, mask, delay, replace);
                    return;
                }
                assert_eq!(elapsed, 4301);
                rig.connected(0);
                assert!(
                    buses
                        .iter()
                        .all(|bus| bus.drop_keys.is_none() && bus.opens == 4)
                );
                std::eprintln!("RF delay {delay} us, loss {loss}, USB reports {reports:?}");
                let battery = rig.events.registration_telemetry();
                assert_eq!(
                    (battery.left.level, battery.right.level),
                    if low == 0 {
                        (Some(20), Some(21))
                    } else {
                        (Some(21), Some(20))
                    }
                );
                assert!(rig.samples.iter().all(|n| *n >= 1));
                assert_eq!(reports.len(), 28);
                for (start, group) in [100, 650, 850, 1150, 1350, 3900, 4200]
                    .into_iter()
                    .zip(reports.as_chunks::<4>().0)
                {
                    let end = match start {
                        850 => [(891, 0, 8), (909, 0, 0)],
                        1150 => [(1191, 1, 0), (1234, 0, 0)],
                        _ => [(start + 59, 1, 0), (start + 84, 0, 0)],
                    };
                    assert_eq!(
                        *group,
                        [(start + 3, 1, 0), (start + 33, 1, 8), end[0], end[1]]
                    );
                }
            });
        }
    }
}
