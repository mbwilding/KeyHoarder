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
        if edge != 0xFFFFFFFF:
            hand.ready_at = edge
    return sys.stdin.buffer.read(size)


class Scanner(Wireless):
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
                for start in (240000, 2650000, 3100000)
            ]
            if sys.argv[3] == "replace":
                self.switches.insert(
                    2,
                    (2770000, 2970000, 1, 2)
                    if self.right
                    else (2740000, 3000000, 4, 0),
                )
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
        value = super().read(uc, offset, size, base)
        if base + offset == TIMER and self.ticks >= self.limit:
            uc.emu_stop()
        return value

    def write(self, uc, offset, size, value, base):
        if mixed and base + offset == SIO + 24 and value == 1 << 21:
            self.reply = exchange(self.ticks, 3 + self.right)
        if base + offset == SIO + 24 and value == 1 << 18:
            response = exchange(self.ticks, self.right)
            self.transfers.append((None, response.ljust(74, b"\xff")))
        super().write(uc, offset, size, value, base)

    def finish(self):
        if mixed and self.selected == 21:
            exchange(self.ticks, 3 + self.right, self.tx)
            self.selected = None
        elif self.selected == 18:
            exchange(self.ticks, self.right, self.tx)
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
    for now in range(3300 if mixed else 4301):
        exchange(now * 1000, 2)
        for board in boards:
            if mixed and now in (2399, 2649, 3099):
                lit = cold or empty or now != 2399
                check(bool(any(board.led_changes[-1][1])) == lit, f"mixed keys {now}")
                check(bool(any(board.strips[-1])) == lit, f"mixed strip {now}")
            if not mixed and now in (2500, 3900):
                check(
                    len(board.strips) == 7 and not any(board.strips[-1]),
                    "strip woke without input",
                )
            for step in range(100, 1001, 100):
                board.advance(now * 1000 + step)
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
    cold = sys.argv[3] == "cold"
    empty = sys.argv[3] == "empty"
    mixed = sys.argv[3] in ("cold", "empty", "mixed", "replace")
    boards = [Scanner(False), Scanner(True)]
    with redirect_stdout(sys.stderr):
        run(Path(sys.argv[1]), int(sys.argv[2]))
