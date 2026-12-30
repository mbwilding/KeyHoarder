//! Sealed scanner and scripted radio on a shared SPI bus.
use crate::{
    board::*, cpu::*, loader::*, rf_boot::MONITOR_REQUESTS as REQUESTS, rf_replies::reply,
    stock::slot,
};
use std::{collections::VecDeque, fs, path::Path};

pub const READY: u32 = 0x400140fc;
const SETUP: [(u16, &[u8]); 3] = [(1, &[1]), (4, b"ABCDEF"), (5, &[0; 8])];
const BATTERY: [(u16, &[u8]); 3] = [(0x25, &[2]), (0x22, &[1]), (0x21, &3850u16.to_le_bytes())];
const READINGS: [(u8, u8); 2] = [(40, 51), (41, 1)];
const FAULTS: [&str; 10] = [
    "delimiter",
    "wrong_command",
    "bad_status",
    "late_checksum",
    "short",
    "long",
    "lost_grant",
    "timeout",
    "checksum",
    "restarted",
];
const ROWS: [[u8; 5]; 3] = [[0; 5], [1, 0, 0, 0, 0], [0; 5]];
type Transfer = (Vec<u8>, Vec<u8>);
type Transfers = VecDeque<Transfer>;

#[derive(Default)]
struct Startup {
    flags: u32,
    mixed: bool,
    armed: Option<u32>,
    sample: Option<u32>,
}

#[derive(Default)]
pub struct Monitor {
    pub transfers: Transfers,
    pub led_changes: Vec<(u32, [u8; 4])>,
    requests: Vec<Vec<u8>>,
    request_times: Vec<u32>,
    first_radio: Option<u32>,
    events: Vec<(u8, u8)>,
    event_times: Vec<u32>,
    delayed: Transfers,
    ready_time: Option<u32>,
    reply_delay: u32,
    repaint_on_input: bool,
    rows: usize,
    wireless: bool,
    held: bool,
    startup: Option<Startup>,
    late_radio: bool,
    retried: Option<u32>,
    blanks: usize,
}

fn idle(status: u8) -> Transfer {
    (vec![255; 2], vec![2, status])
}

fn packet(device: u8, cmd: u8, data: &[u8]) -> Vec<u8> {
    [
        b"DP".as_slice(),
        &slot(cmd, device, data)[2..6 + data.len()],
    ]
    .concat()
}

impl Monitor {
    fn board(right: bool, fault: &str) -> Board<Self> {
        let mut h = Self {
            reply_delay: 75_000,
            ..Self::default()
        };
        h.script(fault);
        Board::new(Replay::new(MASK, "", right, false), h)
    }

    fn held(right: bool) -> Board<Self> {
        let mut board = Self::board(right, "silent");
        board.h.held = true;
        board.h.transfers = VecDeque::from([idle(0x82), idle(0x82)]);
        board
    }

    fn script(&mut self, fault: &str) {
        if fault == "silent" {
            self.transfers = VecDeque::from([(vec![255; 2], vec![255; 2])]);
            return;
        }
        for (cmd, value) in SETUP.into_iter().chain(BATTERY) {
            self.queue(cmd, value, fault);
            if !fault.is_empty() {
                break;
            }
        }
    }

    fn reads(&mut self, reads: &[(u16, &[u8])]) {
        for &(cmd, value) in reads {
            self.queue(cmd, value, "");
        }
    }

    fn roles(&mut self, right: bool, wireless: bool) {
        let pipe = &[1 + u8::from(right)];
        let roles: [(u16, &[u8]); 5] = [
            (0x13, &[2]),
            (0x217, &[8]),
            (0x219, &0x12345678u32.to_le_bytes()),
            (0x11, &[]),
            (0x15, pipe),
        ];
        for (cmd, data) in roles {
            let mut answer = reply(0x8002, &[0; 2]);
            if wireless && cmd == 0x15 {
                answer.extend(reply(0x4012, pipe));
                answer.extend(reply(0x4011, pipe));
            }
            self.exchange(reply(cmd, data), &answer, "");
        }
    }

    fn probe_fault(&mut self, stage: usize, fault: &str) {
        self.transfers.clear();
        self.reads(&SETUP[..stage]);
        let (cmd, value) = SETUP[stage];
        self.queue(cmd, value, fault);
    }

    fn queue(&mut self, command: u16, value: &[u8], fault: &str) {
        let mut answer = reply(command | 0x8000, value);
        match fault {
            "checksum" | "late_checksum" => *answer.last_mut().unwrap() ^= 1,
            "delimiter" => answer[..2].copy_from_slice(b"XX"),
            "wrong_command" => answer = reply(0x8007, value),
            "restarted" => answer = reply(0x4001, &[]),
            _ => (),
        }
        self.exchange(
            reply(command, &[]),
            &answer,
            if fault == "late_checksum" {
                "delay"
            } else {
                fault
            },
        );
    }

    fn exchange(&mut self, request: Vec<u8>, answer: &[u8], fault: &str) {
        let q = &mut self.transfers;
        q.extend([idle(0x82), (vec![2, 1], vec![2, 0x82])]);
        if matches!(fault, "lost_grant" | "bad_status") {
            q.push_back(if fault == "lost_grant" {
                (vec![255; 2], vec![0; 2])
            } else {
                idle(255)
            });
            return;
        }
        let mut sent = vec![u8::try_from(request.len() + 2).unwrap(), 3];
        sent.extend(request);
        let mut received = vec![2, 0x80];
        received.resize(sent.len(), 0);
        q.extend([idle(0x80), (sent, received), idle(0x83)]);
        if matches!(fault, "short" | "long") {
            let len = if fault == "short" { 2 } else { 255 };
            q.extend([
                idle(0x85),
                (vec![2, 2], vec![2, 0x85]),
                (vec![255; 2], vec![len, 3]),
            ]);
            return;
        }
        if matches!(fault, "timeout" | "delay") {
            q.push_back(idle(0x82));
            if fault == "timeout" {
                return;
            }
        }
        Self::read_reply(
            if fault == "delay" {
                &mut self.delayed
            } else {
                q
            },
            answer,
        );
    }

    fn read_reply(q: &mut Transfers, answer: &[u8]) {
        let mut data = vec![u8::try_from(answer.len() + 2).unwrap(), 3];
        data.extend(answer);
        q.extend([
            idle(0x85),
            (vec![2, 2], vec![2, 0x85]),
            (vec![255; data.len()], data),
        ]);
    }

    fn delay_rest(&mut self, script: impl FnOnce(&mut Self)) {
        let initial = std::mem::take(&mut self.transfers);
        script(self);
        self.delayed.append(&mut self.transfers);
        self.transfers = initial;
    }

    fn wireless(right: bool, fault: &str, before_ack: &[u8], after_ack: &[u8]) -> Board<Self> {
        let mut b = Replay::new(MASK, "", right, false);
        b.wait_sites = 2;
        b.max_alarm = 100_000;
        b.press = Some(55_000);
        let mut h = Self {
            wireless: true,
            reply_delay: 75_000,
            ..Self::default()
        };
        if !fault.is_empty() {
            h.script(fault);
            return Board::new(b, h);
        }
        h.reads(&SETUP);
        h.roles(right, true);
        let ack = reply(0x8002, &[0; 2]);
        let ready = reply(0x4011, &[1 + u8::from(right)]);
        let read = if right { 0x211 } else { 0x1f };
        let send = |h: &mut Self, cmd, data: &[u8], more, press| {
            let mut answer = if press {
                [before_ack, &ack, after_ack].concat()
            } else {
                ack.clone()
            };
            if more {
                answer.extend(&ready);
            }
            let packet = packet(3 + u8::from(right), cmd, data);
            h.exchange(reply(0x17 + u16::from(right), &packet), &answer, "");
        };
        h.queue(read, &packet(6, 1, &[]), "");
        send(&mut h, 2, b"DFK4", true, false);
        h.queue(
            read,
            &[
                packet(6, 2, &[]),
                packet(6, 52, &[1, 0, 0, 0]),
                packet(6, 20, &[255, 255, 0, 0]),
                packet(
                    6,
                    21,
                    &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 0, 0, 0x16, 0x2c, 0],
                ),
            ]
            .concat(),
            "",
        );
        send(&mut h, 10, &[0; 5], false, false);
        h.queue(0x25, &[2], "");
        h.queue(0x22, &[2], "");
        send(&mut h, 41, &[2], false, false);
        h.queue(0x21, &[0x3b, 0x10], "");
        send(&mut h, 40, &[100, 0x3b, 0x10], false, false);
        for key in [1, 0, 0] {
            send(&mut h, 10, &[key, 0, 0, 0, 0], false, key == 1);
        }
        Board::new(b, h)
    }
}

impl Hooks for Monitor {
    fn after_wait(&mut self, b: &mut Replay) {
        if b.ready_at == Some(b.ticks) {
            assert!(b.ready_enabled, "GPIO 24 disabled at wake");
            self.ready_time = Some(b.ticks);
        }
    }

    fn read(&mut self, b: &mut Replay, addr: u32) -> Option<u32> {
        if addr == READY {
            if self.held {
                return Some(2);
            }
            if let Some(s) = &mut self.startup {
                assert!(b.ready_enabled, "sample before arming GPIO 24");
                s.sample.get_or_insert(b.ticks);
                return Some(s.flags);
            }
            return Some(if b.ready_at.is_some_and(|t| b.ticks >= t) {
                8
            } else {
                0
            });
        }
        if addr == SPI + 8 && b.selected == Some(18) {
            let transfer = &self.transfers[0];
            let byte = *transfer.1.get(b.received).unwrap_or_else(|| {
                panic!(
                    "Unexpected radio read after {} bytes. Expected {:?}, sent {:?}",
                    b.received, transfer.0, b.tx
                )
            });
            b.received += 1;
            return Some(byte.into());
        }
        None
    }

    fn write(&mut self, b: &mut Replay, addr: u32, value: u32) -> bool {
        if let Some(s) = &mut self.startup {
            assert!(
                !matches!(addr & !0x3000, 0x400140c4 | 0x4001c064),
                "ready pin reconfigured"
            );
            if addr == 0x4001610c && value & 8 != 0 {
                assert!(
                    s.armed.is_none() && b.ticks >= 8_000,
                    "early or repeated arm"
                );
                s.armed = Some(b.ticks);
            }
            if addr == READY {
                assert!(
                    s.sample.is_some() && value == 8 && s.flags & 8 != 0,
                    "unexpected ready acknowledgement"
                );
                s.flags &= !8;
            }
        }
        if matches!(addr, 0x4001610c | 0x4001710c) && value & 8 != 0 {
            b.ready_enabled = addr == 0x4001610c;
        }
        if addr == READY
            && value & 8 != 0
            && let Some(at) = b.ready_at
        {
            assert!(
                b.ticks >= at && b.ready_enabled,
                "unexpected ready acknowledgement"
            );
            self.transfers.append(&mut self.delayed);
            b.ready_at = None;
        }
        if addr == SIO + 24 && value == 1 << 18 {
            if self.late_radio && self.transfers.is_empty() && self.retried.is_none() {
                assert!(b.selected.is_none(), "radio select conflict");
                self.retried = Some(b.ticks);
                self.reads(&SETUP);
                self.roles(b.right, false);
                self.reads(&BATTERY);
            }
            assert_eq!(b.reg[&SPI], 0xb07, "radio requires SPI mode 0");
            assert!(
                b.selected.is_none() && !self.transfers.is_empty(),
                "radio select conflict"
            );
            let mask = (1 << 18) | (1 << 19) | (1 << 21);
            assert_eq!(b.outputs & b.pins & mask, mask, "SPI selects not idle");
            self.first_radio.get_or_insert(b.ticks);
            b.selected = Some(18);
            b.pins &= !value;
            b.tx.clear();
            b.received = 0;
            if let Some(s) = &self.startup {
                assert!(
                    s.armed.unwrap() <= s.sample.unwrap() && s.sample.unwrap() <= b.ticks,
                    "missing initial ready sample"
                );
                assert!(
                    s.flags & 8 == 0 && b.tx.is_empty(),
                    "pending edge or premature traffic"
                );
                if !s.mixed {
                    b.request_stop = true;
                }
            }
            return true;
        }
        false
    }

    fn after_write(&mut self, b: &mut Replay) {
        if self.startup.is_some() {
            assert_eq!(b.outputs & (1 << 24), 0, "GPIO 24 driven");
        }
    }

    fn finish(&mut self, b: &mut Replay) -> bool {
        self.rows = b.rows.len();
        if self.wireless {
            assert_ne!(b.selected, Some(21), "wired transfer in RF mode");
            if b.selected == Some(18)
                && b.tx.starts_with(&[21, 3])
                && b.tx.get(8..11) == Some(b"DP\x0a")
            {
                b.edges.push(b.ticks);
            }
        }
        match b.selected {
            Some(18) => {
                if b.tx.starts_with(&[10, 3]) {
                    self.requests.push(b.tx[2..].to_vec());
                    self.request_times.push(b.ticks);
                }
                let transfer = self.transfers.pop_front().unwrap();
                assert_eq!(b.tx, transfer.0, "unexpected radio transfer");
                if !self.delayed.is_empty() && self.transfers.is_empty() {
                    b.ready_at = Some(b.ticks + self.reply_delay);
                }
                if self.late_radio && transfer.1 == [255; 2] && self.blanks < 100 {
                    self.blanks += 1;
                    self.transfers.push_front(transfer);
                }
            }
            Some(21) if b.tx.starts_with(&[0x22, 3]) && matches!(b.tx[2], 40 | 41) => {
                let (cmd, value) = (b.tx[2], b.tx[6]);
                let voltage: u16 = match (cmd, value) {
                    (40, 51) => 3850,
                    (40, 64) => 3900,
                    (40, 100) => 4050,
                    (40, 254) => 0,
                    (41, _) => 0,
                    _ => panic!("unexpected battery reading {value}"),
                };
                let [lo, hi] = voltage.to_le_bytes();
                let report = [value, lo, hi];
                let payload = if cmd == 40 { &report[..] } else { &report[..1] };
                assert_eq!(
                    b.tx,
                    slot(cmd, 1 + u8::from(b.right), payload),
                    "telemetry packet"
                );
                self.events.push((cmd, value));
                self.event_times.push(b.ticks);
                b.grant = false;
                b.reply = vec![2, 0x80];
            }
            _ => {
                if b.selected == Some(19) && b.tx.starts_with(&[80, 1]) {
                    self.led_changes
                        .push((b.ticks, b.tx[2..6].try_into().unwrap()));
                }
                return false;
            }
        }
        b.selected = None;
        true
    }

    fn after_finish(&mut self, b: &mut Replay) {
        if self.repaint_on_input && b.ready_at.is_some() && b.rows.len() > self.rows {
            let colour = if b.rows.len() == 2 {
                [0, 255, 0, 0, 0]
            } else {
                [0, 0, 255, 0, 0]
            };
            b.pending.push_back(slot(23, 5, &colour));
        }
    }
}

struct Scanner<'a> {
    loader: &'a [u8],
    elf: Vec<u8>,
    image: Vec<u8>,
}

fn check_rows(b: &Replay, min: u32) {
    assert_eq!(b.rows, ROWS, "lost key");
    assert_eq!(b.edges.len(), 3, "unexpected key transition");
    let press = b.press.unwrap();
    for (&edge, start) in b.edges[1..].iter().zip([press, press + 15_000]) {
        assert!(
            (start + min..start + 6_000).contains(&edge),
            "late key at {edge} for {start}"
        );
    }
}

impl<'a> Scanner<'a> {
    fn load(work: &Path, loader: &'a [u8], name: &str) -> Self {
        let read = |ext: &str| fs::read(work.join(format!("scanner.{name}{ext}"))).unwrap();
        Self {
            loader,
            elf: read(".elf"),
            image: read(""),
        }
    }

    fn seals(&self) {
        interrupted_seal(self.loader, &self.image);
        let end = 4096 + u32::from_le_bytes(self.image[16..20].try_into().unwrap()) as usize;
        assert!(
            (4545..=self.image.len()).contains(&end),
            "scanner program length"
        );
        for damage in [
            None,
            Some(Damage::Byte(12)),
            Some(Damage::Byte(4096)),
            Some(Damage::Byte(4356)),
            Some(Damage::Byte(4544)),
            Some(Damage::Byte(end - 1)),
            Some(Damage::Erased),
        ] {
            decide(self.loader, &self.image, 200_000, damage, false, None);
            decide(
                self.loader,
                &self.image,
                50_000,
                damage,
                true,
                Some(90_000_000),
            );
        }
    }

    fn launch(&self, mut board: Board<Monitor>, count: usize) -> Session<Monitor> {
        board.b.stop_at_feed = 0;
        let mut session = board.start(self.loader, &self.elf, false, FULL, false);
        session.run(count);
        session
    }

    fn retry(
        &self,
        mut board: Board<Monitor>,
        press: u32,
        limit: u32,
        count: usize,
    ) -> Session<Monitor> {
        board.b.limit = Some(limit);
        board.b.press = Some(press);
        let session = self.launch(board, count);
        {
            let Board { b, h } = &*session.state.borrow();
            assert_eq!(b.ticks, limit, "retry stalled");
            assert_eq!(b.package, self.image, "scanner package mismatch");
            assert!(
                h.transfers.is_empty() && b.longest <= 1000,
                "retry stalled cable"
            );
            check_rows(b, 3000);
        }
        session
    }

    fn failed_start(&self, board: Board<Monitor>, fault: &str) -> Session<Monitor> {
        let mut session = self.launch(board, 30_000_000);
        {
            let Board { b, h } = &*session.state.borrow();
            if fault == "timeout" {
                assert!(
                    (208_000..=211_000).contains(&b.ticks),
                    "RF timeout deadline"
                );
            }
            assert_eq!(
                session.uc.reg(PC),
                session.halt - 1,
                "unsafe RF stop {fault}"
            );
            assert!(
                h.transfers.is_empty() && b.selected.is_none(),
                "unsafe RF stop {fault}"
            );
        }
        session.stopped(8);
        session
    }

    fn connected(&self, mut board: Board<Monitor>) {
        board.b.limit = Some(900_000);
        let session = self.launch(board, 30_000_000);
        let Board { b, h } = &*session.state.borrow();
        assert!(
            b.wakes == 1 && b.scans < 32 && b.longest > 90_000 && b.loads.len() == 9,
            "RF idle service"
        );
        assert!(
            h.led_changes.last().unwrap().1 == [0, 17, 35, 0] && b.strips.len() == 2,
            "RF lighting"
        );
        let press = b.press.unwrap();
        assert!(
            b.edges.len() == 4
                && b.edges[0] < press
                && (press + 2000..press + 4000).contains(&b.edges[1])
                && (press + 18_000..press + 21_000).contains(&b.edges[2]),
            "RF key timing {:?}",
            b.edges
        );
        let ram = session.uc.read(0x2003c000, 16384);
        let used = ram.len() - ram.iter().take_while(|&&x| x == 0xa5).count();
        assert!(used < 16384, "RF stack overflow");
        eprintln!(
            "RF right={}, stack touched {used}, longest sleep {} us, edges {:?}",
            b.right, b.longest, b.edges
        );
        assert!(
            b.package == self.image && Some(b.ticks) == b.limit && h.transfers.is_empty(),
            "RF stalled"
        );
    }

    fn wireless(&self, right: bool) {
        let new = |fault| Monitor::wireless(right, fault, &[], &[]);
        self.connected(new(""));
        let marker = reply(0x4001, &[]);
        for cut in 1..marker.len() {
            self.connected(Monitor::wireless(right, "", &marker[..cut], &[]));
            self.connected(Monitor::wireless(right, "", &[], &marker[..cut]));
        }
        let restart = |session: &Session<Monitor>, fault| {
            let mut board = new(fault);
            session
                .state
                .borrow()
                .b
                .watchdog_restart(self.loader, &mut board.b);
            board
        };
        for fault in ["silent", "timeout", "checksum", "restarted"] {
            let failed = self.failed_start(new(fault), fault);
            self.connected(restart(&failed, ""));
            let retry = self.failed_start(restart(&failed, fault), fault);
            let blocked = restart(&retry, "").run(self.loader, &self.elf, 1, false, FULL, false);
            let b = &blocked.state.borrow().b;
            assert!(b.loads.is_empty() && b.writes == 0, "RF restart loop");
            eprintln!("right={right} RF {fault} recovered once, persistent failure stopped");
        }
    }

    fn event_order(&self, right: bool) {
        for split in [false, true] {
            let mut board = Monitor::board(right, "silent");
            let h = &mut board.h;
            h.transfers.clear();
            h.reads(&SETUP);
            let fresh: [&[u8]; 3] = [&[2], &[0], &3900u16.to_le_bytes()];
            let previous: [&[u8]; 3] = [&[1], &[2], &3000u16.to_le_bytes()];
            for (i, (cmd, _)) in BATTERY.into_iter().enumerate() {
                let mut event = reply(cmd | 0x4000, fresh[i]);
                let answer = reply(cmd | 0x8000, previous[i]);
                let delay = split && cmd == 0x21;
                if !delay {
                    event.extend(&answer);
                }
                h.exchange(reply(cmd, &[]), &event, "");
                if delay {
                    Monitor::read_reply(&mut h.delayed, &answer);
                }
            }
            let session = self.retry(board, 345_000, 500_000, 50_000_000);
            let h = &mut session.state.borrow_mut().h;
            assert_eq!(h.requests, REQUESTS, "extra battery query");
            assert!(
                h.delayed.is_empty() && h.ready_time.is_some() == split,
                "missing voltage reply"
            );
            h.events.sort_unstable();
            assert_eq!(h.events, [(40, 64), (41, 0)], "stale data");
        }
        eprintln!("Battery monitor right={right} kept fresh events before delayed replies");
    }

    fn delayed_start(&self, right: bool) {
        for stage in 0..SETUP.len() {
            for delay in [75_000, 195_000, 210_000] {
                let mut board = Monitor::board(right, "silent");
                board.h.reply_delay = delay;
                board.h.probe_fault(stage, "delay");
                board.h.delay_rest(|h| {
                    if delay < 200_000 {
                        h.reads(&SETUP[stage + 1..]);
                        h.reads(&BATTERY);
                    } else {
                        h.script("");
                    }
                });
                board.h.repaint_on_input = true;
                let session = self.retry(board, 48_000, 500_000, 30_000_000);
                let Board { b, h } = &*session.state.borrow();
                assert!(h.delayed.is_empty() && b.ready_at.is_none(), "lost wake");
                let prefix = if delay < 200_000 { 0 } else { stage + 1 };
                assert_eq!(
                    h.requests,
                    [&REQUESTS[..prefix], &REQUESTS].concat(),
                    "setup sequence"
                );
                assert_eq!(h.events, READINGS, "missing battery readings");
                if prefix > 0 {
                    assert!(h.request_times[prefix] >= 450_000, "premature retry");
                    assert!(
                        h.event_times.iter().all(|&t| t >= 450_000),
                        "stale telemetry"
                    );
                }
            }
        }
        eprintln!("Battery monitor right={right} passed delayed setup and expiry");
    }

    fn held_ready(&self, right: bool) {
        let mut cuts = 0;
        for (stage, (cmd, data)) in SETUP.into_iter().enumerate() {
            let answer = reply(cmd | 0x8000, data);
            for cut in 1..answer.len() {
                let mut board = Monitor::held(right);
                board.h.reads(&SETUP[..stage]);
                board.h.exchange(reply(cmd, &[]), &answer[..cut], "");
                board.h.script("");
                let session = self.retry(board, 345_000, 750_000, 50_000_000);
                let h = &session.state.borrow().h;
                assert_eq!(
                    h.requests,
                    [&REQUESTS[..=stage], &REQUESTS].concat(),
                    "partial setup"
                );
                assert!(h.request_times[stage + 1] >= 450_000, "early retry");
                assert_eq!(h.events, READINGS, "partial reply telemetry");
                cuts += 1;
            }
        }
        eprintln!("Battery monitor right={right} recovered {cuts} truncated setup replies");
        for stage in 0..BATTERY.len() {
            for busy in [0x83, 0x84] {
                for recover in [false, true] {
                    let mut board = Monitor::held(right);
                    board.h.script("");
                    board.h.reads(&BATTERY[..stage]);
                    board
                        .h
                        .transfers
                        .extend([idle(busy), idle(if recover { 0x82 } else { busy })]);
                    let mut expected = [&REQUESTS[..], &REQUESTS[3..3 + stage]].concat();
                    if recover {
                        board.h.reads(&BATTERY[stage + 1..]);
                        board.h.reads(&BATTERY);
                        expected.extend_from_slice(&REQUESTS[4 + stage..]);
                        expected.extend_from_slice(&REQUESTS[3..]);
                    }
                    let session = self.retry(
                        board,
                        1_140_000,
                        if recover { 2_300_000 } else { 4_200_000 },
                        50_000_000,
                    );
                    let h = &session.state.borrow().h;
                    assert_eq!(h.requests, expected, "expired request repeated");
                    if recover {
                        assert_eq!(h.events.last(), Some(&(41, 1)), "missing next refresh");
                        assert!(*h.event_times.last().unwrap() >= 2_000_000, "early refresh");
                    } else {
                        assert!(
                            h.events.contains(&(40, 254)),
                            "blocked voltage did not expire"
                        );
                    }
                }
            }
        }
        eprintln!("Battery monitor right={right} passed 12 held ready refresh cases");
    }

    fn partial_refresh(&self, right: bool) {
        let mut cuts = 0;
        for (stage, (cmd, data)) in BATTERY.into_iter().enumerate() {
            let answer = reply(cmd | 0x8000, data);
            for cut in 1..answer.len() {
                let mut board = Monitor::held(right);
                let h = &mut board.h;
                h.script("");
                h.reads(&BATTERY[..stage]);
                h.exchange(reply(cmd, &[]), &answer[..cut], "");
                h.reads(&BATTERY[stage + 1..]);
                h.queue(0x25, &[3], "");
                h.queue(0x22, &[2], "");
                h.queue(0x21, &4050u16.to_le_bytes(), "");
                let session = self.retry(board, 1_120_000, 2_300_000, 50_000_000);
                let h = &session.state.borrow().h;
                assert_eq!(
                    h.requests,
                    [&REQUESTS[..], &REQUESTS[3..], &REQUESTS[3..]].concat(),
                    "partial refresh command count"
                );
                assert!(
                    h.events.ends_with(&[(40, 100), (41, 2)]),
                    "stale refresh {stage} {cut} {:?}",
                    h.events
                );
                cuts += 1;
            }
        }
        eprintln!("Battery monitor right={right} recovered {cuts} truncated refresh replies");
    }

    fn split_restart(&self, right: bool) {
        let marker = reply(0x4001, &[]);
        for split in 1..marker.len() {
            for complete in [false, true] {
                let mut board = Monitor::board(right, "");
                board
                    .h
                    .exchange(reply(0x25, &[]), &reply(0x8025, &[2])[..6], "");
                let mut expected = REQUESTS.to_vec();
                let mut events = READINGS.to_vec();
                board.h.delay_rest(|h| {
                    Monitor::read_reply(&mut h.delayed, &marker[..split]);
                    if complete {
                        h.exchange(reply(0x22, &[]), &marker[split..], "");
                        h.script("");
                        expected.extend_from_slice(&REQUESTS[3..5]);
                        expected.extend(REQUESTS);
                        events.extend([(40, 254), (41, 254)]);
                        events.extend(READINGS);
                    } else {
                        h.queue(0x22, &[2], "");
                        h.reads(&BATTERY[2..]);
                        expected.extend_from_slice(&REQUESTS[3..]);
                        events.push((41, 2));
                    }
                });
                let session = self.retry(board, 1_160_000, 1_700_000, 50_000_000);
                let h = &session.state.borrow().h;
                assert_eq!(h.requests, expected, "split restart sequence");
                let deadline = h.request_times[6] + 200_000;
                assert!(
                    h.ready_time.unwrap() < deadline && deadline <= h.request_times[7],
                    "restart did not cross the battery deadline"
                );
                assert_eq!(
                    h.events, events,
                    "restart split={split} complete={complete}"
                );
            }
        }
        eprintln!(
            "Battery monitor right={right} recovered seven split and seven abandoned restarts"
        );
    }

    fn restart_refresh(&self, right: bool) {
        for (stage, (cmd, data)) in BATTERY.into_iter().enumerate() {
            for recover in [false, true] {
                let mut board = Monitor::board(right, "");
                let h = &mut board.h;
                h.reads(&BATTERY[..stage]);
                h.queue(cmd, data, "restarted");
                let mut events = vec![(40, 51), (41, 1), (40, 254), (41, 254)];
                if recover {
                    h.reads(&SETUP);
                    h.reads(&BATTERY[..2]);
                    h.queue(0x21, &4050u16.to_le_bytes(), "");
                    events.extend([(40, 100), (41, 1)]);
                } else {
                    h.script("restarted");
                }
                let session = self.retry(board, 1_120_000, 1_700_000, 50_000_000);
                let Board { b, h } = &*session.state.borrow();
                let suffix = if recover {
                    &REQUESTS[..]
                } else {
                    &REQUESTS[..1]
                };
                assert_eq!(
                    h.requests,
                    [&REQUESTS[..], &REQUESTS[3..4 + stage], suffix].concat(),
                    "refresh retry count"
                );
                assert_eq!(h.events, events, "stale readings after radio restart");
                assert!(
                    h.event_times[3] < b.press.unwrap(),
                    "late battery invalidation"
                );
                assert_eq!(
                    b.ready_enabled, recover,
                    "unexpected refresh interrupt state"
                );
            }
        }
        eprintln!("Battery monitor right={right} passed six refresh restart cases");
    }

    fn retry_start(&self, right: bool) {
        for (fault, stage) in faults(&["timeout", "restarted"], &["silent"]) {
            for recover in [false, true] {
                let mut board = Monitor::board(right, "silent");
                if let Some(stage) = stage {
                    board.h.probe_fault(stage, fault);
                }
                let prefix = stage.map_or(0, |v| v + 1);
                board.h.script(if recover { "" } else { "timeout" });
                let session = self.retry(board, 240_000, 1_200_000, 50_000_000);
                let Board { b, h } = &*session.state.borrow();
                let suffix = if recover {
                    &REQUESTS[..]
                } else {
                    &REQUESTS[..1]
                };
                assert_eq!(
                    h.requests,
                    [&REQUESTS[..prefix], suffix].concat(),
                    "retry command count"
                );
                let start = h.request_times[prefix];
                let earliest = if fault == "restarted" {
                    250_000
                } else {
                    450_000
                };
                assert!(
                    (earliest..earliest + 20_000).contains(&start),
                    "{fault} retry at {start}"
                );
                assert_eq!(
                    h.events,
                    if recover { &READINGS[..] } else { &[] },
                    "retry data"
                );
                assert_eq!(b.ready_enabled, recover, "retry interrupt state");
            }
        }
        eprintln!("Battery monitor right={right} passed 14 retry cases");
    }

    fn refresh(&self, right: bool) {
        let mut board = Monitor::board(right, "");
        board.h.repaint_on_input = true;
        for cycle in 0..4 {
            for (cmd, value) in [
                (0x25, &[2][..]),
                (0x22, &[1]),
                (0x21, &4050u16.to_le_bytes()),
            ] {
                let fault = if cycle < 3 {
                    "timeout"
                } else if cmd == 0x21 {
                    "delay"
                } else {
                    ""
                };
                board.h.queue(cmd, value, fault);
            }
        }
        let session = self.retry(board, 4_050_000, 4_300_000, 100_000_000);
        let Board { b, h } = &*session.state.borrow();
        assert_eq!(h.events.len(), 6, "unexpected telemetry {:?}", h.events);
        let ready = h.ready_time.unwrap();
        let delay = h.event_times[5] - ready;
        assert!(
            ready > 0 && (1..5000).contains(&delay),
            "late GPIO 24 report"
        );
        assert!(b.loads.len() >= 42, "missed wired service");
        assert!(
            (3_000_000..3_100_000).contains(&h.event_times[2]),
            "incorrect expiry"
        );
        for (i, expected) in [[204, 0, 0, 0], [0, 204, 0, 0]].into_iter().enumerate() {
            let edge = b.edges[i + 1];
            let (lit, colour) = h.led_changes[h.led_changes.len() - 2 + i];
            assert!(
                (edge + 1..edge + 10_000).contains(&lit) && colour == expected,
                "missed light change"
            );
            assert!(
                ready - 75_000 < edge && edge < lit && lit < ready,
                "outside delayed reply"
            );
        }
        assert_eq!(
            h.requests,
            [&REQUESTS[..], &REQUESTS[3..].repeat(4)].concat(),
            "unexpected battery refresh requests"
        );
        assert!(b.ready_at.is_none(), "missing delay");
        let values = |cmd| {
            h.events
                .iter()
                .filter_map(|&(c, v)| (c == cmd).then_some(v))
                .collect::<Vec<_>>()
        };
        assert_eq!(values(40), [51, 254, 100], "level recovery");
        assert_eq!(values(41), [1, 254, 1], "status recovery");
        eprintln!(
            "right={right} refresh recovered {delay} us after GPIO 24, edges {:?}, PWM {:?}",
            &b.edges[1..],
            &h.led_changes[h.led_changes.len() - 2..]
        );
    }

    fn startup(&self, right: bool) {
        let cases = faults(&FAULTS, &["", "silent"]);
        for &(fault, stage) in &cases {
            let mut board = Monitor::board(right, if stage.is_some() { "silent" } else { fault });
            if let Some(stage) = stage {
                board.h.probe_fault(stage, fault);
            }
            let session = board.run(self.loader, &self.elf, 0, false, FULL, false);
            let Board { b, h } = &mut *session.state.borrow_mut();
            assert_eq!(b.package, self.image, "package mismatch");
            assert!(
                h.transfers.is_empty(),
                "{fault} missing transactions {}",
                h.transfers.len()
            );
            assert_eq!(
                h.requests,
                &REQUESTS[..h.requests.len()],
                "unexpected startup requests"
            );
            if fault.is_empty() {
                assert_eq!(h.requests, REQUESTS, "missing startup request");
            }
            h.events.sort_unstable();
            assert_eq!(
                h.events,
                if fault.is_empty() { &READINGS[..] } else { &[] },
                "{fault} telemetry"
            );
        }
        eprintln!(
            "Battery monitor right={right} passed {} startup cases",
            cases.len()
        );
    }
}

fn faults<'a>(staged: &[&'a str], other: &[&'a str]) -> Vec<(&'a str, Option<usize>)> {
    staged
        .iter()
        .flat_map(|&fault| (0..SETUP.len()).map(move |i| (fault, Some(i))))
        .chain(other.iter().map(|&fault| (fault, None)))
        .collect()
}

fn ready_startup(work: &Path, loader: &[u8]) {
    for name in ["shared-spi", "mixed-budget"] {
        let scanner = Scanner::load(work, loader, name);
        let mixed = name == "mixed-budget";
        for right in [false, true] {
            for flags in [1, 2, 9, 10] {
                let mut board = Monitor::board(right, "silent");
                board.h.startup = Some(Startup {
                    flags,
                    mixed,
                    ..Default::default()
                });
                if mixed {
                    if flags & 10 != 0 {
                        board.h.transfers.push_back(board.h.transfers[0].clone());
                    }
                    board.b.limit = Some(500_000);
                    board.b.press = Some(410_000);
                    board.b.pairing = Some(0x12345678);
                    board.b.wait_sites = 2;
                    board.b.max_alarm = 100_000;
                }
                let session = scanner.launch(board, 30_000_000);
                let Board { b, h } = &*session.state.borrow();
                let s = h.startup.as_ref().unwrap();
                assert!(
                    b.package == scanner.image && (8000..12_000).contains(&h.first_radio.unwrap()),
                    "{name} first select {:?}",
                    h.first_radio
                );
                assert!(h.events.is_empty(), "telemetry from silent radio");
                if mixed {
                    assert!(
                        Some(b.ticks) == b.limit && h.transfers.is_empty(),
                        "stalled fallback"
                    );
                    assert!(
                        (208_000..225_000).contains(&b.edges[0]),
                        "late wired fallback"
                    );
                    assert_eq!(b.rows, ROWS, "lost wired input");
                }
                eprintln!(
                    "{name} right={right} flags={flags} arm={:?} sample={:?} select={:?}",
                    s.armed, s.sample, h.first_radio
                );
            }
        }
    }
}

pub fn cold_cable(work: &Path, loader: &[u8], name: &str) {
    let scanner = Scanner::load(work, loader, name);
    scanner.seals();
    let dock = name == "dock";
    for right in [false, true] {
        for (fault, stage) in faults(&FAULTS, &["silent", "zero", "erased"]) {
            let unpaired = matches!(fault, "zero" | "erased");
            let mut board = Monitor::board(right, "silent");
            board.h.late_radio = dock;
            board.b.pairing = Some(match fault {
                "zero" => 0,
                "erased" => u32::MAX,
                _ => 0x12345678,
            });
            if unpaired {
                board.h.transfers.clear();
            }
            if let Some(stage) = stage {
                board.h.probe_fault(stage, fault);
                if fault == "restarted" {
                    board.h.queue(SETUP[0].0, SETUP[0].1, "timeout");
                }
            }
            board.b.wait_sites = if dock { 3 } else { 2 };
            board.b.max_alarm = 100_000;
            board.b.limit = Some(if dock { 900_000 } else { 500_000 });
            board.b.press = Some(410_000);
            let session = scanner.launch(board, 30_000_000);
            let Board { b, h } = &mut *session.state.borrow_mut();
            assert!(
                b.package == scanner.image && Some(b.ticks) == b.limit,
                "cold stop {}",
                b.ticks
            );
            if dock && !unpaired {
                assert!(
                    (340_000..480_000).contains(&h.retried.unwrap()),
                    "missed radio retry {:?}",
                    h.retried
                );
            }
            let expected = if dock && !unpaired {
                &READINGS[..]
            } else {
                &[]
            };
            h.events.sort_unstable();
            assert!(
                h.transfers.is_empty() && h.events == expected,
                "unexpected telemetry {:?}",
                h.events
            );
            if fault == "late_checksum" {
                assert!(
                    h.ready_time.is_some_and(|t| t > 0) && h.delayed.is_empty(),
                    "missed delayed radio reply"
                );
            }
            check_rows(b, 2000);
            let window = if unpaired {
                0..20_000
            } else if fault == "restarted" {
                100_000..110_000
            } else {
                208_000..225_000
            };
            assert!(
                window.contains(&b.edges[0]) && b.loads.len() >= 5,
                "late cable recovery {:?}",
                b.edges
            );
            if unpaired {
                assert!(h.first_radio.is_none());
            } else {
                assert!((8000..12_000).contains(&h.first_radio.unwrap()));
            }
            eprintln!(
                "Cold wired fallback {fault} stage={stage:?} right={right}, radio={:?}, edges {:?}",
                h.first_radio, b.edges
            );
        }
    }
}

pub fn main(work: &Path, path: &Path) {
    let loader = loader_image(path);
    ready_startup(work, &loader);
    cold_cable(work, &loader, "mixed-budget");
    let wireless = Scanner::load(work, &loader, "rf-budget");
    wireless.seals();
    for right in [false, true] {
        wireless.wireless(right);
    }
    let scanner = Scanner::load(work, &loader, "shared-spi");
    scanner.seals();
    for right in [false, true] {
        scanner.event_order(right);
        scanner.delayed_start(right);
        scanner.held_ready(right);
        scanner.partial_refresh(right);
        scanner.retry_start(right);
        scanner.split_restart(right);
        scanner.restart_refresh(right);
        scanner.refresh(right);
        scanner.startup(right);
    }
}
