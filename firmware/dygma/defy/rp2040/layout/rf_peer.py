# /// script
# dependencies = ["unicorn==2.1.4"]
# ///
"""Connect two emulated RP2040 scanners to the Neuron USB test rig."""

import struct
import sys
from contextlib import redirect_stdout
from pathlib import Path

from check import check
from monitor import Wireless
from replay import FULL, SIO, TIMER, loader_image

output = sys.stdout.buffer


def exchange(now, side, data=b""):
    output.write(struct.pack("<IBB", now, side, len(data)) + data)
    output.flush()
    left, right, size = struct.unpack("<IIB", sys.stdin.buffer.read(9))
    for hand, edge in zip(boards, (left, right)):
        startup = hand.restart_at
        if level_only and startup <= edge < startup + 1000 and hand.level_delay is None:
            hand.level_at = edge
        elif edge != 0xFFFFFFFF:
            hand.ready_at = edge
    return sys.stdin.buffer.read(size)


class Scanner(Wireless):
    level_at = None
    level_delay = None
    level_seen = False
    rearms = 0
    pending_status = False
    stale_at = None
    retried = False
    invalid_reads = 0

    def script(self, failure):
        self.max_alarm = 100000
        self.stop_at_feed = None
        self.press = None
        if mixed:
            self.pairing = 0xA12B34CD if cold else 0x12345678
            if empty:
                self.pairing = 0xFFFFFFFF if self.right else 0
            self.switches = [
                (start + 30000, start + 55000, 1, 2)
                if self.right
                else (start, start + 80000, 4, 0)
                for start in ((first * 1000, 1400000) if sync else (first * 1000, 2650000, 3100000))
            ]
            if timed:
                layer = 1120000 if self.right else 900000
                self.switches.insert(1, (layer, layer + 60000, 0, 0))
                row, col = (1, 2) if self.right else (4, 0)
                if self.right != wired_right:
                    self.switches.append((9980000, 10100000, row, col))
                elif scenario in ("released", "wake"):
                    self.switches.insert(0, (5000, 90000, row, col))
                    if scenario == "wake":
                        self.switches.insert(1, (165000, 205000, row, col))
                elif boundary is not None:
                    self.switches[:0] = [(5000, boundary, row, col), (165000, 205000, row, col)]
                    if bounce is not None:
                        check(bounce in ("held", "released"), "invalid contact state")
                        start = boundary + (3000 if bounce == "held" else 1000)
                        end = 140000 if bounce == "held" else start + 1000
                        self.switches.insert(1, (start, end, row, col))
                    if second_end is not None:
                        other = (4, 0) if self.right else (1, 2)
                        self.switches.insert(1, (5000, second_end, *other))
                elif scenario == "fallback":
                    self.switches.insert(0, (5000, 140000, row, col))
            if held or sys.argv[3] == "replace":
                self.switches.insert(
                    2,
                    (2770000, p_end, 1, 2)
                    if self.right
                    else (2740000, ctrl_end, 4, 0),
                )
            if self.right and sys.argv[3] == "retap":
                self.switches.insert(3, (2820000, 2840000, 1, 2))
            return
        start = 320000 if self.right else 200000
        self.switches = [
            (start, start + 60000, 0, 0),
            (130000, 155000, 1, 2) if self.right else (100000, 180000, 4, 0),
        ]
        for start in (650000, 850000, 1150000, 1350000, 3900000, 4200000):
            self.switches.append(
                (start + 30000, start + 55000, 1, 2)
                if self.right
                else (start, start + 80000, 4, 0)
            )

    def read(self, uc, offset, size, base):
        if base + offset == 0x400140FC and self.level_at is not None and self.ticks >= self.level_at:
            self.level_seen = True
            return 2
        value = super().read(uc, offset, size, base)
        if held and base + offset == 0x400140FC and self.ticks < self.restart_at:
            return value | 2
        if base + offset == TIMER and self.ticks >= self.limit:
            uc.emu_stop()
        return value

    @property
    def restart_at(self):
        return 510000 if self.right else 310000

    def write(self, uc, offset, size, value, base):
        if mixed and base + offset == SIO + 24 and value == 1 << 21:
            self.reply = exchange(self.ticks, 3 + self.right)
        if base + offset == SIO + 24 and value == 1 << 18:
            if self.level_at is not None and self.ticks >= self.level_at:
                check(self.level_seen, "radio selected before sampling ready")
                if self.level_delay is None:
                    self.level_delay = self.ticks - self.level_at
                if not stale or self.stale_at is not None:
                    self.level_at = None
            if held and self.ticks < self.restart_at:
                self.invalid_reads += 1
                check(self.invalid_reads <= 2, "radio polled with ready stuck high")
                self.transfers.append((b"\xff\xff", b"\xff\xff"))
                return super().write(uc, offset, size, value, base)
            response = exchange(self.ticks, self.right)
            if stale and self.level_delay is not None and not self.retried:
                check(response == b"\x02\x85", "expected pending restart")
                if self.stale_at is None:
                    self.stale_at = self.ticks
                    response = b"\x02\x82"
                else:
                    check(self.ticks - self.stale_at < 2000, "late idle retry")
                    self.retried = True
            self.pending_status = rearm and response == b"\x02\x85"
            if self.pending_status and self.rearms == 0:
                response = b"\x02\x82"
            self.transfers.append((None, response.ljust(74, b"\xff")))
        super().write(uc, offset, size, value, base)

    def finish(self):
        if mixed and self.selected == 21:
            exchange(self.ticks, 3 + self.right, self.tx)
            self.selected = None
        elif self.selected == 18 and self.transfers[0][0] is None:
            exchange(self.ticks, self.right, self.tx)
            if self.pending_status and self.ready_at is None:
                self.ready_at = self.ticks
                self.rearms += 1
            self.transfers.popleft()
            self.selected = None
        else:
            super().finish()


def run(work, low):
    loader = loader_image(work / "scanner.uf2")
    name = "scanner.mixed-budget" if mixed else "scanner.rf-budget"
    elf = (work / (name + ".elf")).read_bytes()
    image = (work / name).read_bytes()
    for board in boards:
        board.uc, board.pc, board.halt, _ = board.start(loader, elf, False, FULL, False)
        check(board.package == image, "RF package mismatch")
    duration = 10200 if continuous else 10000 if timed else 3300 if mixed else 4301
    if boundary is not None:
        duration = 235
    if sync:
        duration = 1600
    for now in range(duration):
        exchange(now * 1000, 2)
        for board in boards:
            if (uncabled and now == first + 160) or (mixed and not timed and now in (2399, 2649, 3099)):
                lit = (cold and not uncabled) or empty or now != 2399
                check(bool(any(board.led_changes[-1][1])) == lit, f"mixed keys {now}")
                check(bool(any(board.strips[-1])) == lit, f"mixed strip {now}")
            if not mixed and now in (2500, 3900):
                check(
                    len(board.strips) == 7 and not any(board.strips[-1]),
                    "strip woke without input",
                )
            for step in range(100, 1001, 100):
                board.advance(now * 1000 + step)
    if boundary is not None or sync:
        return
    if timed:
        off = bytes(4)
        for board in boards:
            wired = wired_right if board.right else wired_left
            key, strip = (204, 127) if wired else (102, 64)
            red, green = bytes([key, 0, 0, 0]), bytes([0, key, 0, 0])
            blue, white = bytes([0, 0, strip, 0]), bytes([0, 0, 0, strip])
            keys = [off, red, green, red, green, red, off, red, off, red]
            strips = [off, blue, white, blue, white, blue, off, blue, off, blue]
            check([v for _, v in board.led_changes] == keys, f"timed key colours {board.led_changes}")
            check(board.strips == [v * 53 for v in strips], "timed strip colours")
        for index, edge in enumerate((900000, 960000, 1120000, 1180000), start=2):
            left, right = (b.led_changes[index][0] for b in boards)
            print("Layer edge", edge, left - edge, right - edge)
            check(abs(left - right) <= (3000 if wired_left or wired_right else 999), f"timed layer skew {left} {right}")
            check(0 < min(left, right) - edge and max(left, right) - edge < 12000,
                  "timed layer response")
        return
    if held:
        check(all(board.invalid_reads == 2 for board in boards), "missing failed status")
    if rearm:
        print("ready reassertions", [board.rearms for board in boards])
        check(all(board.rearms >= 2 for board in boards), "missing reassertion")
    if stale:
        check(all(board.retried for board in boards), "missing idle retry")
    if level_only:
        delays = [board.level_delay for board in boards]
        print(sys.argv[3], "ready level delays (us)", delays)
        check(all(d is not None and 0 <= d <= 102000 for d in delays), "missed ready level")
    if mixed:
        return
    for board in boards:
        red = bytes([102, 0, 0, 0])
        green = bytes([0, 102, 0, 0])
        check(
            [v for _, v in board.led_changes]
            == [bytes(4), red, green, red, green, red, bytes(4), red],
            f"key lighting {board.led_changes}",
        )
        glow = [bytes(4), bytes.fromhex("00004000")] + [
            bytes.fromhex("00000040"),
            bytes.fromhex("00004000"),
        ] * 2
        check(2430000 <= board.led_changes[6][0] < 2450000, "idle timeout")
        check(3900000 <= board.led_changes[7][0] < 3912000, "unexpected key wake")
        glow.append(bytes(4))
        if board.right != low:
            glow.append(glow[1])
        check(board.strips == [colour * 53 for colour in glow], "strip sequence")
    for edge, left, right in zip(
        (200000, 260000, 320000, 380000),
        boards[0].led_changes[2:6],
        boards[1].led_changes[2:6],
        strict=True,
    ):
        check(
            abs(left[0] - right[0]) < 1000,
            "halves changed colour more than a millisecond apart",
        )
        for timestamp, _ in (left, right):
            check(
                0 < timestamp - edge < 12000, f"late RF layer edge {timestamp - edge}"
            )
    print(
        "RF layer delays (us)",
        [
            [
                t - start
                for (t, _), start in zip(
                    board.led_changes[2:6],
                    (200000, 260000, 320000, 380000),
                    strict=True,
                )
            ]
            for board in boards
        ],
    )


if __name__ == "__main__":
    rearm = sys.argv[3] == "rearm"
    stale = sys.argv[3] in ("stale", "wired-stale")
    level_only = stale or sys.argv[3] in ("level", "wired-level")
    uncabled = rearm or sys.argv[3] in ("uncabled", "level", "missed", "stale")
    first = int(sys.argv[4])
    held = sys.argv[3] in ("held", "release", "retap")
    ctrl_end, p_end = (int(t) * 1000 for t in sys.argv[5:7])
    boundary = int(sys.argv[7]) * 1000 if len(sys.argv) >= 8 else None
    second_end = int(sys.argv[8]) * 1000 if len(sys.argv) >= 9 else None
    bounce = sys.argv[9] if len(sys.argv) == 10 else None
    cold = held or uncabled or sys.argv[3] in ("cold", "late", "wired-level", "wired-stale")
    empty = sys.argv[3] == "empty"
    scenario, _, hand = sys.argv[3].partition("-")
    fallback = scenario in ("fallback", "released", "wake")
    wired_left = sys.argv[3] == "timed-right" or (fallback and hand == "left")
    wired_right = sys.argv[3] == "timed-left" or (fallback and hand == "right")
    continuous = sys.argv[3] == "continuous"
    timed = continuous or wired_left or wired_right or sys.argv[3] == "timed"
    sync = scenario == "sync"
    mixed = sync or timed or cold or empty or sys.argv[3] in ("mixed", "replace")
    boards = [Scanner(False), Scanner(True)]
    with redirect_stdout(sys.stderr):
        run(Path(sys.argv[1]), int(sys.argv[2]))
