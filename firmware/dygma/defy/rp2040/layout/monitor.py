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
from rf_replies import reply
from unicorn import UC_PROT_READ
from unicorn.arm_const import UC_ARM_REG_PC


class Monitor(Replay):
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
        for command, value in [
            (1, b"\x01"),
            (4, b"ABCDEF"),
            (5, bytes(8)),
            (0x25, b"\x02"),
            (0x22, b"\x01"),
            (0x21, struct.pack("<H", 3850)),
        ]:
            self.queue(command, value, failure)
            if failure:
                return

    def queue(self, command, value, failure=None):
        request = reply(command, b"")
        answer = reply(command | 0x8000, value)
        if failure == "checksum":
            answer = answer[:-1] + bytes([answer[-1] ^ 1])
        if failure == "restarted":
            answer = reply(0x4001, b"")
        self.exchange(request, answer, failure)

    def exchange(self, request, answer, failure=None):
        self.transfers.extend(
            [
                (b"\xff\xff", b"\x02\x82"),
                (b"\x02\x01", b"\x02\x82"),
                (b"\xff\xff", b"\x02\x80"),
                (
                    bytes([len(request) + 2, 3]) + request,
                    b"\x02\x80" + bytes(len(request)),
                ),
                (b"\xff\xff", b"\x02\x83"),
            ]
        )
        if failure in ("timeout", "delay"):
            self.transfers.append((b"\xff\xff", b"\x02\x82"))
            if failure == "timeout":
                return
        destination = self.delayed if failure == "delay" else self.transfers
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
            expected, _ = self.transfers.popleft()
            check(
                self.tx == expected, f"radio {self.tx.hex()} expected {expected.hex()}"
            )
            if self.delayed and not self.transfers:
                self.ready_at = self.ticks + 75000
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
            if self.ready_at is not None and len(self.rows) > rows:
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
        for cmd, data in [(1, b"\x01"), (4, b"ABCDEF"), (5, bytes(8))]:
            self.queue(cmd, data)
        pipe = bytes([1 + self.right])
        ack = reply(0x8002, bytes(2))
        ready = reply(0x4011, pipe)
        for cmd, data in [
            (0x13, b"\x02"),
            (0x217, b"\x08"),
            (0x219, bytes.fromhex("78563412")),
            (0x11, b""),
            (0x15, pipe),
        ]:
            self.exchange(
                reply(cmd, data),
                ack + (reply(0x4012, pipe) + ready if cmd == 0x15 else b""),
            )
        read = 0x211 if self.right else 0x1F

        def send(cmd, data, more=False):
            self.exchange(
                reply(0x17 + self.right, packet(3 + self.right, cmd, data)),
                ack + (ready if more else b""),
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
            send(10, bytes([key, 0, 0, 0, 0]))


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


def refresh(loader, elf, image, right):
    board = Monitor(right)
    board.stop_at_feed = None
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


def cold_cable(work, loader, name="mixed-budget"):
    elf = (work / f"scanner.{name}.elf").read_bytes()
    image = (work / f"scanner.{name}").read_bytes()
    seals(loader, image)
    reads = [(1, b"\x01"), (4, b"ABCDEF"), (5, bytes(8))]
    faults = list(product(("timeout", "checksum", "restarted"), range(len(reads))))
    faults.extend((name, None) for name in ("silent", "zero", "erased"))
    for right, (fault, stage) in product((False, True), faults):
        unpaired = fault in ("zero", "erased")
        board = Monitor(right, "silent")
        board.pairing = {"zero": 0, "erased": 0xFFFFFFFF}.get(fault, 0x12345678)
        if unpaired or stage is not None:
            board.transfers.clear()
        if stage is not None:
            for cmd, data in reads[:stage]:
                board.queue(cmd, data)
            board.queue(*reads[stage], fault)
            if fault == "restarted":
                board.queue(*reads[0], "timeout")
        board.wait_sites = 3 if name == "dock" else 2
        board.max_alarm = 100000
        board.stop_at_feed = None
        board.limit = 500000
        board.press = 410000
        uc, run, halt, _ = board.start(loader, elf, False, FULL, False)
        uc.emu_start(run, halt - 1, count=30000000)
        check(
            board.package == image and board.ticks == board.limit,
            f"cold stop {board.ticks}",
        )
        check(not board.transfers and not board.events, "unexpected telemetry")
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
        refresh(loader, elf, image, right)
        for failure in (None, "silent", "timeout", "checksum", "restarted"):
            board = Monitor(right, failure)
            board.run(loader, elf, 0, strip=FULL)
            check(board.package == image, "package mismatch")
            check(
                not board.transfers,
                f"{failure}: missing transactions {len(board.transfers)}",
            )
            expected = [] if failure else [(40, 51), (41, 1)]
            check(
                sorted(board.events) == expected, f"{failure}: telemetry {board.events}"
            )


def seals(loader, image):
    interrupted_seal(loader, image)
    for damage in (None, 12, 4096, 4356, 4544, len(image.rstrip(b"\0")) - 1, "erased"):
        loader_decision(loader, image, 200000, damage)
        loader_decision(loader, image, 50000, damage, True, 90000000)


if __name__ == "__main__":
    if sys.argv[3:] == ["--dock"]:
        cold_cable(Path(sys.argv[1]), loader_image(sys.argv[2]), "dock")
    else:
        main(Path(sys.argv[1]), sys.argv[2])
