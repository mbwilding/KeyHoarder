use super::*;
use bus::VersionReply;
use std::{
    env,
    io::{Read, Write},
    process::{Command, Stdio},
};

#[test]
#[ignore = "cargo xtask scanner-budget --monitor builds both ARM scanners first"]
fn paired_arm_scanners() {
    run(&[
        (3, false, "cut-ack"),
        (3, true, "retap"),
        (1, true, "release"),
        (2, true, "release"),
        (3, true, "release"),
        (3, false, "retap"),
        (1, false, "release"),
        (2, false, "release"),
        (3, false, "release"),
        (1, false, "held"),
        (2, false, "held"),
        (3, false, "held"),
        (3, false, "stale"),
        (3, false, "wired-stale"),
        (3, false, "rearm"),
        (3, false, "missed"),
        (3, false, "level"),
        (3, false, "wired-level"),
        (3, false, "uncabled"),
        (3, false, "late"),
        (3, false, "replace"),
        (3, false, "empty"),
        (0, false, "rf"),
        (0, true, "rf"),
        (1, false, "mixed"),
        (2, false, "mixed"),
        (3, false, "mixed"),
        (3, false, "cold"),
    ]);
}

#[test]
#[ignore = "needs the mixed ARM scanner from cargo xtask scanner-budget --monitor"]
fn sync_timeout_on_arm_scanners() {
    for reply in [
        VersionReply::Normal,
        VersionReply::Delayed,
        VersionReply::Full,
        VersionReply::Backlog {
            free: 0,
            stale_status: true,
        },
        VersionReply::Backlog {
            free: 10,
            stale_status: false,
        },
    ] {
        run_with_reply(&[(1, false, "sync"), (2, false, "sync")], reply);
    }
}

fn run(cases: &[(u8, bool, &str)]) {
    run_with_reply(cases, VersionReply::Normal)
}

fn run_with_reply(cases: &[(u8, bool, &str)], reply: VersionReply) {
    let work = env::var_os("DEFY_SCANNER_WORK").unwrap();
    for (delay, fragment) in REPLIES.into_iter().rev() {
        for &(mask, loss, mode) in cases {
            let cut_ack = mode == "cut-ack";
            let mode = if cut_ack { "held" } else { mode };
            let sync = mode == "sync";
            let replace = mode == "replace";
            let held = matches!(mode, "held" | "release" | "retap");
            let ends = match (mode, mask) {
                ("release", 1) => [2830, 2970],
                ("release", 2) => [3000, 2805],
                ("release", 3) => [2830, 2805],
                ("retap", _) => [3000, 2805],
                _ => [3000, 2970],
            };
            let missed = mode == "missed";
            let uncabled = missed || matches!(mode, "uncabled" | "level" | "rearm" | "stale");
            let first: u32 = match mode {
                "sync" => 520,
                "missed" => 1050,
                "level" | "stale" => 760,
                "uncabled" | "rearm" => 640,
                _ => 240,
            };
            let late = held || uncabled || matches!(mode, "late" | "wired-level" | "wired-stale");
            let cold = late || mode == "cold";
            let empty = mode == "empty";
            let plug = if (cold && !uncabled) || empty {
                0
            } else {
                2400
            };
            let mixed = mask != 0;
            session(delay, fragment, sleep::idle, |io, rig, poll| {
                let low = usize::from(!loss);
                let mut child = Command::new(env::var_os("DEFY_REPLAY").unwrap())
                    .arg("rf-peer")
                    .arg(&work)
                    .args([["0", "1"][low], mode])
                    .arg(std::format!("{first}"))
                    .args(ends.map(|end| std::format!("{end}")))
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                let input = child.stdout.as_mut().unwrap();
                let output = child.stdin.as_mut().unwrap();
                let mut buses = [1, 2].map(|pipe| Bus::new(pipe, delay, fragment));
                let identities = [*b"Lradio", *b"Rradio"];
                for (i, bus) in buses.iter_mut().enumerate() {
                    bus.identity = identities[i];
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
                let active = usize::from(mask == 2);
                if sync {
                    buses[active].drop_levels = 1;
                }
                let mut irq = [(); 2].map(|_| interrupts::Interrupts::default());
                let mut reports = Vec::new();
                let mut elapsed = 0;
                let mut wired = 0;
                let mut attached_at = [None; 2];
                let mut resumed_at = [None; 2];
                let mut joins = [0; 2];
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
                        if cut_ack && elapsed == 2800 {
                            for bus in &mut buses {
                                bus.key_ack = bus::KeyAck::Truncate(match delay {
                                    0 => 3,
                                    100 => 6,
                                    _ => 9,
                                });
                            }
                        }
                        if sync && elapsed == 565 {
                            buses[active].version_reply = reply;
                            buses[active].lose_read_and_sync(now, &mut irq[active]);
                        }
                        if sync && elapsed == 1200 {
                            assert_eq!(buses[active].level_requests.len(), 1);
                            assert_eq!(buses[active].versions, 2);
                            if matches!(reply, VersionReply::Full | VersionReply::Backlog { .. }) {
                                assert_eq!(buses[active].syncs, 2);
                            }
                        }
                        if loss && mixed {
                            for (i, end) in ends.iter().enumerate() {
                                if elapsed == *end && mask & (1 << i) != 0 {
                                    buses[i].drop_keys = Some([0; 5]);
                                }
                            }
                        } else if loss && matches!(elapsed, 260 | 380) {
                            buses[usize::from(elapsed == 380)].drop_keys = Some([0; 5]);
                        }
                        if !mixed && loss {
                            // Only the right radio sees the outage while the lights are idle.
                            match elapsed {
                                2600 => {
                                    joins = rig.connections;
                                    buses[1].paused = true;
                                    buses[1].set_offline(true, now, &mut irq[1]);
                                    buses[1].drop_probes = 1;
                                }
                                2660 => {
                                    buses[1].paused = false;
                                    buses[1].set_offline(false, now, &mut irq[1]);
                                }
                                3200 => {
                                    assert_eq!(rig.connections, [joins[0], joins[1] + 1]);
                                    rig.connected(0);
                                }
                                _ => (),
                            }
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
                        if late {
                            for (i, startup) in [310, 510].into_iter().enumerate() {
                                if elapsed == startup {
                                    assert_eq!((buses[i].opens, buses[i].identity_reads), (0, 0));
                                    buses[i].restart(now, &mut irq[i]);
                                    if missed {
                                        assert!(irq[i].pulse.take().is_some());
                                    }
                                }
                            }
                            if missed && elapsed == 900 {
                                assert!(reports.is_empty());
                                for (bus, pin) in buses.iter().zip(&mut irq) {
                                    assert_eq!((bus.opens, bus.identity_reads), (0, 0));
                                    assert!(pin.pulse.replace(now + 100).is_none());
                                }
                            }
                        } else if cold && matches!(elapsed, 2200 | 2655) {
                            for i in 0..2 {
                                assert_eq!(buses[i].opens, 0);
                                assert_eq!(buses[i].identity_reads, usize::from(elapsed == 2655));
                                buses[i].restart(now, &mut irq[i]);
                                buses[i].identity = if elapsed == 2200 {
                                    [0; 6]
                                } else {
                                    identities[i]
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
                        wired = if held {
                            if elapsed < 2800 { 3 } else { 3 ^ mask }
                        } else if empty && (450..900).contains(&elapsed) {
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
                                if !held && mask & (1 << i) == 0 {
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
                        if uncabled && elapsed == first - 20 {
                            rig.connected(0);
                            assert!(reports.is_empty());
                            assert!(
                                buses
                                    .iter()
                                    .all(|bus| bus.opens == 1 && bus.identity_reads == 1)
                            );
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
                if sync {
                    assert_eq!(elapsed, 1600);
                    rig.connected(0);
                    std::eprintln!("Sync {reply:?} {delay} hand {active} {reports:?}");
                    assert_eq!(buses[active].opens, 1);
                    assert_eq!(buses[1 - active].opens, 1);
                    let battery = rig.events.registration_telemetry();
                    assert_eq!(
                        [battery.left.level, battery.right.level],
                        [Some(51), Some(64)]
                    );
                    let first_up = [(579, 1, 0), (604, 0, 8)][active];
                    assert_eq!(reports.len(), 8);
                    assert_eq!(
                        reports,
                        [
                            (523, 1, 0),
                            (553, 1, 8),
                            first_up,
                            (reports[3].0, 0, 0),
                            (1403, 1, 0),
                            (1433, 1, 8),
                            (1459, 1, 0),
                            (1484, 0, 0),
                        ]
                    );
                    let release = match reply {
                        VersionReply::Normal => 665..=669,
                        VersionReply::Delayed => 669..=673,
                        VersionReply::Full => 689..=695,
                        VersionReply::Backlog { .. } => 689..=700,
                        VersionReply::Silent => unreachable!(),
                    };
                    assert!(release.contains(&reports[3].0));
                    return;
                }
                if mixed {
                    assert_eq!(elapsed, 3300);
                    if cut_ack {
                        assert!(buses.iter().all(|b| b.key_ack == bus::KeyAck::Normal));
                    }
                    std::eprintln!(
                        "Mixed {delay} mask {mask} mode {mode} cable {attached_at:?} RF {resumed_at:?}"
                    );
                    for i in 0..2 {
                        if held && mask & (1 << i) == 0 {
                            assert!((208..240).contains(&attached_at[i].unwrap()));
                            assert_eq!(resumed_at[i], None);
                        } else if mask & (1 << i) != 0 {
                            let window = if empty {
                                0..16
                            } else if cold && !uncabled {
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
                            if late {
                                assert_eq!(buses[i].identity_reads, 1);
                            }
                            if cold || empty {
                                assert_eq!(buses[i].opens, 1);
                            }
                            assert!((2800..3100).contains(&resumed_at[i].unwrap()));
                        }
                    }
                    if loss {
                        assert!(buses.iter().all(|bus| bus.drop_keys.is_none()));
                        std::eprintln!("Lost release {delay} {mask} {mode} {reports:?}");
                    }
                    let mut extra = Vec::new();
                    if replace || held {
                        let [ctrl, p] = ends;
                        extra.extend([(2740, 1, 0), (2770, 1, 8)]);
                        if ctrl < p {
                            extra.extend([(ctrl, 0, 8), (p, 0, 0)]);
                        } else {
                            extra.push((p, 1, 0));
                            if mode == "retap" {
                                extra.extend([(2820, 1, 8), (2840, 1, 0)]);
                            }
                            extra.push((ctrl, 0, 0));
                        }
                    }
                    super::mixed::check(&reports, mask, delay, &extra, first, loss);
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
