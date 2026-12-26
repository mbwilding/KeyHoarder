# /// script
# dependencies = ["unicorn==2.1.4"]
# ///
"""Replay the sealed monitor with a scripted coprocessor on the shared SPI bus."""

import struct
import sys
from collections import deque
from itertools import product
from pathlib import Path

from check import check
from replay import (
    FULL,
    MASK,
    SIO,
    SPI,
    Replay,
    interrupted_seal,
    loader_decision,
    loader_image,
    slot,
)
from rf_boot import MONITOR_REQUESTS
from rf_replies import reply
from unicorn import UC_PROT_READ
from unicorn.arm_const import UC_ARM_REG_PC


SETUP_READS = [(1, b"\x01"), (4, b"ABCDEF"), (5, bytes(8))]
BATTERY_READS = [(0x25, b"\x02"), (0x22, b"\x01"), (0x21, struct.pack("<H", 3850))]
PROBE_FAILURES = (
    "delimiter", "wrong_command", "bad_status", "late_checksum", "short",
    "long", "lost_grant", "timeout", "checksum", "restarted",
)


class Monitor(Replay):
    reply_delay = 75000
    repaint_on_input = False
    pairing = None

    def start(self, loader, elf, inject, strip, command):
        uc, run, halt, panic = super().start(loader, elf, inject, strip, command)
        if self.pairing is not None:
            sector = 0x101FF000
            uc.mem_map(sector, 4096, UC_PROT_READ)
            uc.mem_write(sector, struct.pack("<I", self.pairing) + b"\xff" * 4092)
        return uc, run, halt, panic

    def __init__(self, right, failure=None):
        super().__init__(MASK, None, right)
        self.requests = []
        self.request_times = []
        self.first_radio = None
        self.events = []
        self.delayed = []
        self.ready_time = None
        self.led_changes = []
        self.event_times = []
        self.transfers = deque()
        self.script(failure)

    def script(self, failure):
        if failure == "silent":
            self.transfers = deque([(b"\xff\xff", b"\xff\xff")])
            return
        for command, value in SETUP_READS + BATTERY_READS:
            self.queue(command, value, failure)
            if failure:
                return

    def roles(self):
        return [
            (0x13, b"\x02"),
            (0x217, b"\x08"),
            (0x219, bytes.fromhex("78563412")),
            (0x11, b""),
            (0x15, bytes([1 + self.right])),
        ]

    def probe_fault(self, stage, failure):
        self.transfers.clear()
        for cmd, data in SETUP_READS[:stage]:
            self.queue(cmd, data)
        self.queue(*SETUP_READS[stage], failure)

    def queue(self, command, value, failure=None):
        request = reply(command, b"")
        answer = reply(command | 0x8000, value)
        if failure in ("checksum", "late_checksum"):
            answer = answer[:-1] + bytes([answer[-1] ^ 1])
        if failure == "delimiter":
            answer = b"XX" + answer[2:]
        if failure == "wrong_command":
            answer = reply(0x8007, value)
        if failure == "restarted":
            answer = reply(0x4001, b"")
        self.exchange(request, answer, "delay" if failure == "late_checksum" else failure)

    def exchange(self, request, answer, failure=None):
        self.transfers.extend(
            [
                (b"\xff\xff", b"\x02\x82"),
                (b"\x02\x01", b"\x02\x82"),
            ]
        )
        if failure in ("lost_grant", "bad_status"):
            status = bytes(2) if failure == "lost_grant" else b"\x02\xff"
            self.transfers.append((b"\xff\xff", status))
            return
        self.transfers.extend(
            [
                (b"\xff\xff", b"\x02\x80"),
                (
                    bytes([len(request) + 2, 3]) + request,
                    b"\x02\x80" + bytes(len(request)),
                ),
                (b"\xff\xff", b"\x02\x83"),
            ]
        )
        if failure in ("short", "long"):
            length = 2 if failure == "short" else 255
            self.transfers.extend([
                (b"\xff\xff", b"\x02\x85"),
                (b"\x02\x02", b"\x02\x85"),
                (b"\xff\xff", bytes([length, 3])),
            ])
            return
        if failure in ("timeout", "delay"):
            self.transfers.append((b"\xff\xff", b"\x02\x82"))
            if failure == "timeout":
                return
        destination = self.delayed if failure == "delay" else self.transfers
        self.read_reply(destination, answer)

    @staticmethod
    def read_reply(destination, answer):
        destination.extend(
            [
                (b"\xff\xff", b"\x02\x85"),
                (b"\x02\x02", b"\x02\x85"),
                (
                    bytes([255]) * (len(answer) + 2),
                    bytes([len(answer) + 2, 3]) + answer,
                ),
            ]
        )

    def wait(self, uc, address, size, context):
        super().wait(uc, address, size, context)
        if self.ready_at is not None and self.ticks == self.ready_at:
            check(self.ready_enabled, "GPIO 24 disabled at wake")
            self.ready_time = self.ticks

    def read(self, uc, offset, size, base):
        addr = base + offset
        if addr == 0x400140FC:
            return 8 if self.ready_at is not None and self.ticks >= self.ready_at else 0
        if addr == SPI + 8 and self.selected == 18:
            i = self.received
            self.received += 1
            return self.transfers[0][1][i]
        return super().read(uc, offset, size, base)

    def write(self, uc, offset, size, value, base):
        addr = base + offset
        if addr in (0x4001610C, 0x4001710C) and value & 8:
            self.ready_enabled = addr == 0x4001610C
        if addr == 0x400140FC and value & 8 and self.ready_at is not None:
            check(
                self.ticks >= self.ready_at and self.ready_enabled,
                "unexpected ready acknowledgement",
            )
            self.transfers.extend(self.delayed)
            self.delayed.clear()
            self.ready_at = None
        if base + offset == SIO + 24 and value == 1 << 18:
            check(self.reg.get(SPI) == 0xB07, "radio requires SPI mode 0")
            check(self.selected is None and self.transfers, "radio select conflict")
            mask = (1 << 18) | (1 << 19) | (1 << 21)
            check(self.outputs & self.pins & mask == mask, "SPI selects not idle")
            if self.first_radio is None:
                self.first_radio = self.ticks
            self.selected = 18
            self.pins &= ~value
            self.tx.clear()
            self.received = 0
            return
        super().write(uc, offset, size, value, base)

    def finish(self):
        if self.selected == 18:
            if self.tx[:2] == bytes([10, 3]):
                self.requests.append(bytes(self.tx[2:]))
                self.request_times.append(self.ticks)
            expected, _ = self.transfers.popleft()
            check(
                self.tx == expected, f"radio {self.tx.hex()} expected {expected.hex()}"
            )
            if self.delayed and not self.transfers:
                self.ready_at = self.ticks + self.reply_delay
            self.selected = None
        elif (
            self.selected == 21
            and self.tx[:2] == b"\x22\x03"
            and self.tx[2] in (40, 41)
        ):
            cmd = self.tx[2]
            value = self.tx[6]
            check(
                self.tx == slot(cmd, 1 + self.right, bytes([value])), "telemetry packet"
            )
            self.events.append((cmd, value))
            self.event_times.append(self.ticks)
            self.grant = False
            self.reply = b"\x02\x80"
            self.selected = None
        else:
            rows = len(self.rows)
            if self.selected == 19 and self.tx[:2] == bytes([80, 1]):
                self.led_changes.append((self.ticks, bytes(self.tx[2:6])))
            super().finish()
            if self.repaint_on_input and self.ready_at is not None and len(self.rows) > rows:
                colour = (
                    bytes([255, 0, 0, 0])
                    if len(self.rows) == 2
                    else bytes([0, 255, 0, 0])
                )
                self.pending.append(slot(23, 5, b"\0" + colour))


def packet(device, cmd, data=b""):
    return b"DP" + slot(cmd, device, data)[2 : 6 + len(data)]


class Wireless(Monitor):
    wait_sites = 2

    def __init__(self, right, failure=None, *, before_ack=b"", after_ack=b""):
        self.before_ack = before_ack
        self.after_ack = after_ack
        super().__init__(right, failure)

    def finish(self):
        check(self.selected != 21, "wired transfer in RF mode")
        if (
            self.selected == 18
            and self.tx[0:2] == bytes([21, 3])
            and self.tx[8:11] == b"DP\x0a"
        ):
            self.edges.append(self.ticks)
        super().finish()

    def script(self, failure):
        self.max_alarm = 100000
        self.press = 55000
        if failure:
            super().script(failure)
            return
        for cmd, data in SETUP_READS:
            self.queue(cmd, data)
        ack = reply(0x8002, bytes(2))
        pipe = bytes([1 + self.right])
        ready = reply(0x4011, pipe)
        for cmd, data in self.roles():
            self.exchange(
                reply(cmd, data),
                ack + (reply(0x4012, pipe) + ready if cmd == 0x15 else b""),
            )
        read = 0x211 if self.right else 0x1F

        def send(cmd, data, more=False, press=False):
            answer = self.before_ack + ack + self.after_ack if press else ack
            self.exchange(
                reply(0x17 + self.right, packet(3 + self.right, cmd, data)),
                answer + (ready if more else b""),
            )

        self.queue(read, packet(6, 1))
        send(2, b"DFK4", True)
        self.queue(
            read,
            packet(6, 2)
            + packet(6, 52, bytes([1, 0, 0, 0]))
            + packet(6, 20, bytes([255, 255, 0, 0]))
            + packet(6, 21, bytes.fromhex("465e248c0000000000162c00")),
        )
        send(10, bytes(5))
        self.queue(0x25, b"\x02")
        self.queue(0x22, b"\x02")
        send(41, b"\x02")
        self.queue(0x21, bytes.fromhex("3b10"))
        send(40, b"\x64")
        for key in (1, 0, 0):
            send(10, bytes([key, 0, 0, 0, 0]), press=key == 1)


def failed_start(board, loader, elf, fault):
    board.stop_at_feed = None
    uc, run, halt, _ = board.start(loader, elf, False, FULL, False)
    uc.emu_start(run, halt - 1, count=30000000)
    if fault == "timeout":
        check(208000 <= board.ticks <= 211000, "RF timeout deadline")
    check(
        uc.reg_read(UC_ARM_REG_PC) == halt - 1
        and not board.transfers
        and board.selected is None,
        f"unsafe RF stop {fault}",
    )
    board.stopped(uc, halt, 8)


def connected(board, loader, elf, image):
    board.limit = 900000
    board.stop_at_feed = None
    uc, run, halt, _ = board.start(loader, elf, False, FULL, False)
    uc.emu_start(run, halt - 1, count=30000000)
    check(
        board.wakes == 1
        and board.scans < 32
        and board.longest > 90000
        and len(board.loads) == 9,
        "RF idle service",
    )
    check(
        board.led_changes[-1][1] == bytes([0, 17, 35, 0]) and len(board.strips) == 2,
        "RF lighting",
    )
    print(f"RF matrix reports {board.edges}")
    check(
        len(board.edges) == 4
        and board.edges[0] < board.press
        and 2000 <= board.edges[1] - board.press < 4000
        and 3000 <= board.edges[2] - board.press - 15000 < 6000,
        "RF key timing",
    )
    used = len(uc.mem_read(0x2003C000, 16384).lstrip(b"\xa5"))
    check(used < 16384, "RF stack overflow")
    print(
        f"RF right={board.right}, stack touched {used}, longest sleep {board.longest} us"
    )
    check(
        board.package == image and board.ticks == board.limit and not board.transfers,
        "RF stalled",
    )


def wireless(work, loader):
    elf = (work / "scanner.rf-budget.elf").read_bytes()
    image = (work / "scanner.rf-budget").read_bytes()
    seals(loader, image)
    for right in [False, True]:
        connected(Wireless(right), loader, elf, image)
        marker = reply(0x4001, b"")
        for cut in range(1, len(marker)):
            connected(Wireless(right, before_ack=marker[:cut]), loader, elf, image)
            connected(Wireless(right, after_ack=marker[:cut]), loader, elf, image)
        for fault in ("silent", "timeout", "checksum", "restarted"):
            failed = Wireless(right, fault)
            failed_start(failed, loader, elf, fault)
            recovered = failed.watchdog_restart(loader, Wireless(right))
            connected(recovered, loader, elf, image)
            retry = failed.watchdog_restart(loader, Wireless(right, fault))
            failed_start(retry, loader, elf, fault)
            blocked = retry.watchdog_restart(loader, Wireless(right))
            blocked.run(loader, elf, 1, strip=FULL)
            check(not blocked.loads and not blocked.writes, "RF restart loop")
            print(
                f"right={right} RF {fault}: recovered once, persistent failure stopped"
            )


def event_order(loader, elf, image, right):
    for split in (False, True):
        board = Monitor(right, "silent")
        board.transfers.clear()
        for cmd, value in SETUP_READS:
            board.queue(cmd, value)
        events = (b"\x02", b"\x00", struct.pack("<H", 3900))
        previous = (b"\x01", b"\x02", struct.pack("<H", 3000))
        for (cmd, _), fresh, old in zip(BATTERY_READS, events, previous, strict=True):
            event = reply(cmd | 0x4000, fresh)
            answer = reply(cmd | 0x8000, old)
            delay = split and cmd == 0x21
            board.exchange(reply(cmd, b""), event if delay else event + answer)
            if delay:
                board.read_reply(board.delayed, answer)
        run_retry(board, loader, elf, image, 345000, 500000)
        check(tuple(board.requests) == MONITOR_REQUESTS, "extra battery query")
        check(not board.delayed and (board.ready_time is not None) == split, "missing voltage reply")
        check(sorted(board.events) == [(40, 64), (41, 0)], f"stale data {board.events}")
    print(f"Battery monitor right={right} kept fresh events before delayed replies")


def delayed_start(loader, elf, image, right):
    for stage, delay in product(range(len(SETUP_READS)), (75000, 195000, 210000)):
        board = Monitor(right, "silent")
        board.reply_delay = delay
        board.probe_fault(stage, "delay")
        initial = board.transfers
        board.transfers = deque()
        if delay < 200000:
            for cmd, value in SETUP_READS[stage + 1:] + BATTERY_READS:
                board.queue(cmd, value)
        else:
            board.script(None)
        board.delayed.extend(board.transfers)
        board.transfers = initial
        board.stop_at_feed = None
        board.limit = 500000
        board.press = 48000
        board.repaint_on_input = True
        uc, run, halt, _ = board.start(loader, elf, False, FULL, False)
        uc.emu_start(run, halt - 1, count=30000000)
        check(board.ticks == board.limit and board.package == image, "startup stalled")
        check(not board.transfers and board.longest <= 1000, "wired service stalled")
        check(board.rows == [bytes(5), bytes([1, 0, 0, 0, 0]), bytes(5)], "lost key")
        for edge, start in zip(board.edges[1:], (48000, 63000), strict=True):
            check(3000 <= edge - start < 6000, "late key during startup")
        check(not board.delayed and board.ready_at is None, "lost wake")
        prefix = () if delay < 200000 else MONITOR_REQUESTS[:stage + 1]
        check(tuple(board.requests) == prefix + MONITOR_REQUESTS, "setup sequence")
        check(board.events == [(40, 51), (41, 1)], "missing battery readings")
        if prefix:
            check(board.request_times[len(prefix)] >= 450000, "premature retry")
            check(min(board.event_times) >= 450000, "stale telemetry")
    print(f"Battery monitor right={right} passed delayed setup and expiry")


def run_retry(board, loader, elf, image, press, limit):
    board.stop_at_feed = None
    board.limit = limit
    board.press = press
    uc, run, halt, _ = board.start(loader, elf, False, FULL, False)
    uc.emu_start(run, halt - 1, count=50000000)
    check(board.ticks == limit and board.package == image, "retry stalled")
    check(not board.transfers and board.longest <= 1000, "retry stalled cable")
    check(board.rows == [bytes(5), bytes([1, 0, 0, 0, 0]), bytes(5)], "lost retry key")
    for edge, start in zip(board.edges[1:], (press, press + 15000), strict=True):
        check(3000 <= edge - start < 6000, "late key during retry")


class HeldReady(Monitor):
    idle = (b"\xff\xff", b"\x02\x82")

    def __init__(self, right):
        super().__init__(right, "silent")
        self.transfers = deque([self.idle, self.idle])

    def read(self, uc, offset, size, base):
        if base + offset == 0x400140FC:
            return 2
        return super().read(uc, offset, size, base)


def held_ready(loader, elf, image, right):
    cuts = 0
    for stage, (cmd, data) in enumerate(SETUP_READS):
        answer = reply(cmd | 0x8000, data)
        for cut in range(1, len(answer)):
            board = HeldReady(right)
            for earlier, value in SETUP_READS[:stage]:
                board.queue(earlier, value)
            board.exchange(reply(cmd, b""), answer[:cut])
            board.script(None)
            run_retry(board, loader, elf, image, 345000, 750000)
            prefix = MONITOR_REQUESTS[:stage + 1]
            check(tuple(board.requests) == prefix + MONITOR_REQUESTS, "partial setup")
            check(board.request_times[len(prefix)] >= 450000, "early retry")
            check(board.events == [(40, 51), (41, 1)], "partial reply telemetry")
            cuts += 1
    print(f"Battery monitor right={right} recovered {cuts} truncated setup replies")

    for stage, busy, recover in product(range(3), (0x83, 0x84), (False, True)):
        board = HeldReady(right)
        board.script(None)
        for cmd, data in BATTERY_READS[:stage]:
            board.queue(cmd, data)
        blocked = (b"\xff\xff", bytes([2, busy]))
        board.transfers.extend([blocked, board.idle if recover else blocked])
        expected = MONITOR_REQUESTS + MONITOR_REQUESTS[3:3 + stage]
        if recover:
            for cmd, data in BATTERY_READS[stage + 1:] + BATTERY_READS:
                board.queue(cmd, data)
            expected += MONITOR_REQUESTS[4 + stage:] + MONITOR_REQUESTS[3:]
        run_retry(board, loader, elf, image, 1140000, 2300000 if recover else 4200000)
        check(tuple(board.requests) == expected, "expired request repeated")
        if recover:
            check(board.events[-1] == (41, 1) and board.event_times[-1] >= 2000000,
                  "missing next refresh")
        else:
            check((40, 254) in board.events, "blocked voltage did not expire")
    print(f"Battery monitor right={right} passed 12 held ready refresh cases")


def partial_refresh(loader, elf, image, right):
    cuts = 0
    for stage, (cmd, data) in enumerate(BATTERY_READS):
        answer = reply(cmd | 0x8000, data)
        for cut in range(1, len(answer)):
            board = HeldReady(right)
            board.script(None)
            for earlier, value in BATTERY_READS[:stage]:
                board.queue(earlier, value)
            board.exchange(reply(cmd, b""), answer[:cut])
            for later, value in BATTERY_READS[stage + 1:]:
                board.queue(later, value)
            board.queue(0x25, b"\x03")
            board.queue(0x22, b"\x02")
            board.queue(0x21, struct.pack("<H", 4050))
            run_retry(board, loader, elf, image, 1120000, 2300000)
            check(tuple(board.requests) == MONITOR_REQUESTS + MONITOR_REQUESTS[3:] * 2,
                  "partial refresh command count")
            check(board.events[-2:] == [(40, 100), (41, 2)], f"stale refresh {stage} {cut} {board.events}")
            cuts += 1
    print(f"Battery monitor right={right} recovered {cuts} truncated refresh replies")


def split_restart(loader, elf, image, right):
    marker = reply(0x4001, b"")
    for split, complete in product(range(1, len(marker)), (False, True)):
        board = Monitor(right)
        board.exchange(reply(0x25, b""), reply(0x8025, b"\x02")[:6])
        setup = board.transfers
        board.transfers = deque()
        board.read_reply(board.delayed, marker[:split])
        readings = [(40, 51), (41, 1)]
        if complete:
            board.exchange(reply(0x22, b""), marker[split:])
            board.script(None)
            expected = MONITOR_REQUESTS + MONITOR_REQUESTS[3:5] + MONITOR_REQUESTS
            events = readings + [(40, 254), (41, 254)] + readings
        else:
            board.queue(0x22, b"\x02")
            board.queue(*BATTERY_READS[-1])
            expected = MONITOR_REQUESTS + MONITOR_REQUESTS[3:]
            events = readings + [(41, 2)]
        board.delayed.extend(board.transfers)
        board.transfers = setup
        run_retry(board, loader, elf, image, 1160000, 1700000)
        check(tuple(board.requests) == expected, "split restart sequence")
        check(board.ready_time < board.request_times[6] + 200000 <= board.request_times[7],
              "restart did not cross the battery deadline")
        check(board.events == events, f"restart split={split} complete={complete} {board.events}")
    print(f"Battery monitor right={right} recovered seven split and seven abandoned restarts")


def restart_refresh(loader, elf, image, right):
    for stage, recover in product(range(len(BATTERY_READS)), (False, True)):
        board = Monitor(right)
        for cmd, value in BATTERY_READS[:stage]:
            board.queue(cmd, value)
        board.queue(*BATTERY_READS[stage], "restarted")
        expected = [(40, 51), (41, 1), (40, 254), (41, 254)]
        if recover:
            for cmd, value in SETUP_READS + BATTERY_READS[:-1]:
                board.queue(cmd, value)
            board.queue(0x21, struct.pack("<H", 4050))
            expected.extend([(40, 100), (41, 1)])
        else:
            board.script("restarted")
        run_retry(board, loader, elf, image, 1120000, 1700000)
        prefix = MONITOR_REQUESTS + MONITOR_REQUESTS[3:4 + stage]
        suffix = MONITOR_REQUESTS if recover else MONITOR_REQUESTS[:1]
        check(tuple(board.requests) == prefix + suffix, "refresh retry count")
        check(board.events == expected, "stale readings after radio restart")
        check(board.event_times[3] < board.press, "late battery invalidation")
        check(board.ready_enabled == recover, "unexpected refresh interrupt state")
    print(f"Battery monitor right={right} passed six refresh restart cases")


def retry_start(loader, elf, image, right):
    faults = list(product(("timeout", "restarted"), range(len(SETUP_READS))))
    faults.append(("silent", None))
    for (fault, stage), recover in product(faults, (False, True)):
        board = Monitor(right, "silent")
        prefix = ()
        if stage is not None:
            board.probe_fault(stage, fault)
            prefix = MONITOR_REQUESTS[:stage + 1]
        board.script(None if recover else "timeout")
        run_retry(board, loader, elf, image, 240000, 1200000)
        suffix = MONITOR_REQUESTS if recover else MONITOR_REQUESTS[:1]
        check(tuple(board.requests) == prefix + suffix, "retry command count")
        start = board.request_times[len(prefix)]
        earliest = 250000 if fault == "restarted" else 450000
        check(earliest <= start < earliest + 20000, f"{fault} retry at {start}")
        check(board.events == ([(40, 51), (41, 1)] if recover else []), "retry data")
        check(board.ready_enabled == recover, "retry interrupt state")
    print(f"Battery monitor right={right} passed {len(faults) * 2} retry cases")


def refresh(loader, elf, image, right):
    board = Monitor(right)
    board.stop_at_feed = None
    board.repaint_on_input = True
    board.limit = 4300000
    board.press = 4050000
    for cycle in range(4):
        for cmd, value in [
            (0x25, b"\x02"),
            (0x22, b"\x01"),
            (0x21, struct.pack("<H", 4050)),
        ]:
            board.queue(
                cmd, value, "timeout" if cycle < 3 else "delay" if cmd == 0x21 else None
            )
    uc, run, halt, _ = board.start(loader, elf, False, FULL, False)
    uc.emu_start(run, halt - 1, count=100000000)
    check(len(board.events) == 6, f"unexpected telemetry {board.events}")
    check(
        board.ready_time and 0 < board.event_times[-1] - board.ready_time < 5000,
        "late GPIO 24 report",
    )
    check(len(board.loads) >= 42 and board.longest <= 1000, "missed wired service")
    check(
        board.rows == [bytes(5), bytes([1, 0, 0, 0, 0]), bytes(5)],
        "lost key transition",
    )
    check(3000000 <= board.event_times[2] < 3100000, "incorrect expiry")
    for edge, start, (lit, colour), expected in zip(
        board.edges[1:],
        (board.press, board.press + 15000),
        board.led_changes[-2:],
        (bytes([204, 0, 0, 0]), bytes([0, 204, 0, 0])),
        strict=True,
    ):
        check(3000 <= edge - start < 6000, "late key transition")
        check(0 < lit - edge < 10000 and colour == expected, "missed light change")
        check(
            board.ready_time - 75000 < edge < lit < board.ready_time,
            "outside delayed reply",
        )
    check(board.ticks == board.limit and board.package == image, "refresh stalled")
    check(tuple(board.requests) == MONITOR_REQUESTS + MONITOR_REQUESTS[3:] * 4,
          "unexpected battery refresh requests")
    check(not board.transfers and board.ready_at is None, "missing delay")
    check([v for c, v in board.events if c == 40] == [51, 254, 100], "level recovery")
    check([v for c, v in board.events if c == 41] == [1, 254, 1], "status recovery")

    print(
        f"right={right} refresh recovered {board.event_times[-1] - board.ready_time} us after GPIO 24, edges {board.edges[1:]}, PWM {[t for t, _ in board.led_changes[-2:]]}"
    )


class ReadyStartup(Monitor):
    def __init__(self, right, mixed, flags):
        super().__init__(right, "silent")
        self.flags = flags
        self.mixed = mixed
        if mixed and flags & (2 | 8):
            self.transfers *= 2
        self.sample = None
        self.armed = None
        self.stop_at_feed = None
        if mixed:
            self.limit = 500000
            self.press = 410000
            self.pairing = 0x12345678
            self.wait_sites = 2
            self.max_alarm = 100000

    def read(self, uc, offset, size, base):
        if base + offset == 0x400140FC:
            check(self.ready_enabled, "sample before arming GPIO 24")
            if self.sample is None:
                self.sample = self.ticks
            return self.flags
        return super().read(uc, offset, size, base)

    def write(self, uc, offset, size, value, base):
        addr = base + offset
        check(addr & ~0x3000 not in (0x400140C4, 0x4001C064), "ready pin reconfigured")
        if addr == 0x4001610C and value & 8:
            check(self.armed is None and self.ticks >= 8000, "early or repeated arm")
            self.armed = self.ticks
        if addr == 0x400140FC:
            check(self.sample is not None and value == 8 and self.flags & 8,
                  "unexpected ready acknowledgement")
            self.flags &= ~8
        super().write(uc, offset, size, value, base)
        check(not self.outputs & (1 << 24), "GPIO 24 driven")
        if addr == SIO + 24 and value == 1 << 18:
            check(self.sample is not None and self.armed <= self.sample <= self.ticks,
                  "missing initial ready sample")
            check(not self.flags & 8 and not self.tx, "pending edge or premature traffic")
            if not self.mixed:
                uc.emu_stop()


def ready_startup(work, loader):
    for name in ("shared-spi", "mixed-budget"):
        elf = (work / f"scanner.{name}.elf").read_bytes()
        image = (work / f"scanner.{name}").read_bytes()
        for right, flags in product((False, True), (1, 2, 9, 10)):
            board = ReadyStartup(right, name == "mixed-budget", flags)
            uc, run, halt, _ = board.start(loader, elf, False, FULL, False)
            uc.emu_start(run, halt - 1, count=30000000)
            check(board.package == image and board.first_radio in range(8000, 12000),
                  f"{name} first select {board.first_radio}")
            check(not board.events, "telemetry from silent radio")
            if board.mixed:
                check(board.ticks == board.limit and not board.transfers, "stalled fallback")
                check(board.edges[0] in range(208000, 225000), "late wired fallback")
                check(board.rows == [bytes(5), bytes([1, 0, 0, 0, 0]), bytes(5)],
                      f"lost wired input {board.rows}")
            print(f"{name} right={right} flags={flags} arm={board.armed} "
                  f"sample={board.sample} select={board.first_radio}")


class LateRadio(Monitor):
    """Stay blank for one request, then answer the first setup retry normally."""

    retried = None
    blanks = 0

    def finish(self):
        blank = self.selected == 18 and self.transfers[0]
        super().finish()
        if blank and blank[1] == b"\xff\xff" and self.blanks < 100:
            self.blanks += 1
            self.transfers.appendleft(blank)

    def write(self, uc, offset, size, value, base):
        if (
            base + offset == SIO + 24
            and value == 1 << 18
            and not self.transfers
            and self.retried is None
        ):
            check(self.selected is None, "radio select conflict")
            self.retried = self.ticks
            for cmd, data in SETUP_READS:
                self.queue(cmd, data)
            for cmd, data in self.roles():
                self.exchange(reply(cmd, data), reply(0x8002, bytes(2)))
            for cmd, data in BATTERY_READS:
                self.queue(cmd, data)
        super().write(uc, offset, size, value, base)


def cold_cable(work, loader, name="mixed-budget"):
    elf = (work / f"scanner.{name}.elf").read_bytes()
    image = (work / f"scanner.{name}").read_bytes()
    seals(loader, image)
    faults = list(product(PROBE_FAILURES, range(len(SETUP_READS))))
    faults.extend((name, None) for name in ("silent", "zero", "erased"))
    for right, (fault, stage) in product((False, True), faults):
        unpaired = fault in ("zero", "erased")
        board = (LateRadio if name == "dock" else Monitor)(right, "silent")
        board.pairing = {"zero": 0, "erased": 0xFFFFFFFF}.get(fault, 0x12345678)
        if unpaired:
            board.transfers.clear()
        if stage is not None:
            board.probe_fault(stage, fault)
            if fault == "restarted":
                board.queue(*SETUP_READS[0], "timeout")
        board.wait_sites = 3 if name == "dock" else 2
        board.max_alarm = 100000
        board.stop_at_feed = None
        board.limit = 900000 if name == "dock" else 500000
        board.press = 410000
        uc, run, halt, _ = board.start(loader, elf, False, FULL, False)
        uc.emu_start(run, halt - 1, count=30000000)
        check(
            board.package == image and board.ticks == board.limit,
            f"cold stop {board.ticks}",
        )
        if name == "dock":
            check(unpaired or board.retried in range(340000, 480000),
                  f"missed radio retry {board.retried}")
        expected = [(40, 51), (41, 1)] if name == "dock" and not unpaired else []
        check(not board.transfers and sorted(board.events) == expected,
              f"unexpected telemetry {board.events}")
        if fault == "late_checksum":
            check(board.ready_time and not board.delayed, "missed delayed radio reply")
        for edge, start in zip(board.edges[1:], (board.press, board.press + 15000), strict=True):
            check(2000 <= edge - start < 6000, f"late wired input {board.edges}")
        check(
            board.rows == [bytes(5), bytes([1, 0, 0, 0, 0]), bytes(5)],
            f"cold keys {board.rows}",
        )
        window = range(20000) if unpaired else range(208000, 225000)
        if fault == "restarted":
            window = range(100000, 110000)
        check(board.edges[0] in window and len(board.loads) >= 5, f"late cable recovery {board.edges}")
        check(
            board.first_radio is None if unpaired else board.first_radio in range(8000, 12000),
            f"unexpected first radio select {board.first_radio}",
        )
        print(f"Cold wired fallback {fault} stage={stage} right={right}, "
              f"radio={board.first_radio}, edges {board.edges}")


def main(work, path):
    loader = loader_image(path)
    ready_startup(work, loader)
    cold_cable(work, loader)
    wireless(work, loader)
    elf = (work / "scanner.shared-spi.elf").read_bytes()
    image = (work / "scanner.shared-spi").read_bytes()
    seals(loader, image)
    for right in [False, True]:
        event_order(loader, elf, image, right)
        delayed_start(loader, elf, image, right)
        held_ready(loader, elf, image, right)
        partial_refresh(loader, elf, image, right)
        retry_start(loader, elf, image, right)
        split_restart(loader, elf, image, right)
        restart_refresh(loader, elf, image, right)
        refresh(loader, elf, image, right)
        cases = [(None, None), ("silent", None)]
        cases.extend(product(PROBE_FAILURES, range(len(SETUP_READS))))
        for failure, stage in cases:
            board = Monitor(right, "silent" if stage is not None else failure)
            if stage is not None:
                board.probe_fault(stage, failure)
            board.run(loader, elf, 0, strip=FULL)
            check(board.package == image, "package mismatch")
            check(
                not board.transfers,
                f"{failure}: missing transactions {len(board.transfers)}",
            )
            check(tuple(board.requests) == MONITOR_REQUESTS[:len(board.requests)],
                  "unexpected startup requests")
            if not failure:
                check(tuple(board.requests) == MONITOR_REQUESTS, "missing startup request")
            expected = [] if failure else [(40, 51), (41, 1)]
            check(
                sorted(board.events) == expected, f"{failure}: telemetry {board.events}"
            )
        print(f"Battery monitor right={right} passed {len(cases)} startup cases")


def seals(loader, image):
    interrupted_seal(loader, image)
    end = 4096 + struct.unpack_from("<I", image, 16)[0]
    check(4544 < end <= len(image), "scanner program length")
    for damage in (None, 12, 4096, 4356, 4544, end - 1, "erased"):
        loader_decision(loader, image, 200000, damage)
        loader_decision(loader, image, 50000, damage, True, 90000000)


if __name__ == "__main__":
    if sys.argv[3:] == ["--dock"]:
        cold_cable(Path(sys.argv[1]), loader_image(sys.argv[2]), "dock")
    else:
        main(Path(sys.argv[1]), sys.argv[2])
