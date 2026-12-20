# /// script
# dependencies = ["unicorn==2.1.4"]
# ///
"""Replay the published loader exit and the sealed Rust wired application."""

import hashlib
import struct
import subprocess
import sys
import zlib
from functools import cache
from pathlib import Path

from check import check, inspect
from package import VERSION, build
from unicorn import (
    UC_ARCH_ARM,
    UC_MODE_MCLASS,
    UC_MODE_THUMB,
    UC_PROT_EXEC,
    UC_PROT_READ,
    UC_PROT_WRITE,
    Uc,
)
from unicorn.arm_const import (
    UC_ARM_REG_IPSR,
    UC_ARM_REG_LR,
    UC_ARM_REG_PC,
    UC_ARM_REG_PRIMASK,
    UC_ARM_REG_R0,
    UC_ARM_REG_R1,
    UC_ARM_REG_R2,
    UC_ARM_REG_SP,
    UC_CPU_ARM_CORTEX_M0,
)

metadata_for = cache(inspect)

FLASH = 0x10000000
RAM = 0x20000000
CLK = 0x40008000
RESET = 0x4000C000
SYS = 0x40028000
USB = 0x4002C000
TIMER = 0x40054028
WD = 0x40058000
SPI = 0x4003C000
SIO = 0xD0000000
DMA = 0x50000000
PIO = 0x50200000
MASK = 0x1FBEDA3


def read_file(path, digest):
    data = Path(path).read_bytes()
    check(hashlib.sha256(data).hexdigest() == digest, f"unexpected file {path}")
    return data


def loader_image(path):
    data = read_file(
        path, "d4f81277d51ab507fc41bfee44a31b54a478a6647ab232d3d9432ce3e4df37b6"
    )
    image = bytearray()
    for i in range(74):
        block = data[i * 512 : (i + 1) * 512]
        expected = (
            0x0A324655,
            0x9E5D5157,
            0x2000,
            FLASH + i * 256,
            256,
            i,
            74,
            0xE48BFF56,
        )
        check(struct.unpack_from("<8I", block) == expected, "unexpected loader block")
        check(struct.unpack_from("<I", block, 508)[0] == 0x0AB16F30, "UF2 trailer")
        image.extend(block[32:288])
    return bytes(image)


def cpu():
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M0)
    uc.mem_map(FLASH, 0x40000, UC_PROT_EXEC | UC_PROT_READ)
    uc.mem_map(RAM, 0x42000, UC_PROT_READ | UC_PROT_WRITE)
    uc.reg_write(UC_ARM_REG_SP, RAM + 0x40000)
    return uc


def word(uc, addr):
    return struct.unpack("<I", uc.mem_read(addr, 4))[0]


def execute(uc, start, stop):
    uc.emu_start(FLASH + (start | 1), FLASH + stop, count=200)
    check(
        uc.reg_read(UC_ARM_REG_PC) == FLASH + stop,
        f"did not reach {stop:#x}, PC {uc.reg_read(UC_ARM_REG_PC):#x}",
    )


def read_region(uc, offset, expected):
    saved_sp = uc.reg_read(UC_ARM_REG_SP)
    dispatch = 0x910 + 2 * uc.mem_read(FLASH + 0x910 + ord("R") - ord("B"), 1)[0]
    execute(uc, dispatch, 0x354)
    check(uc.reg_read(UC_ARM_REG_R1) == 8, "region request size")
    uc.mem_write(
        uc.reg_read(UC_ARM_REG_R0), struct.pack("<II", 0x5000 + offset, len(expected))
    )
    execute(uc, uc.reg_read(UC_ARM_REG_LR) - FLASH, 0x39AC)
    src = uc.reg_read(UC_ARM_REG_R1)
    size = uc.reg_read(UC_ARM_REG_R2)
    check((src, size) == (FLASH + 0x5000 + offset, len(expected)), "read extent")
    uc.mem_write(uc.reg_read(UC_ARM_REG_R0), bytes(uc.mem_read(src, size)))
    execute(uc, uc.reg_read(UC_ARM_REG_LR) - FLASH, 0x4B0)
    check(uc.reg_read(UC_ARM_REG_R1) == len(expected), "read reply size")
    check(uc.mem_read(uc.reg_read(UC_ARM_REG_R0), size) == expected, "read reply")
    uc.reg_write(UC_ARM_REG_SP, saved_sp)


def validate(uc, package, damaged=None, resume=0):
    data = bytearray(package)
    if damaged is not None:
        data[damaged] ^= 1
    uc.mem_write(FLASH + 0x5000, bytes(data))
    uc.reg_write(UC_ARM_REG_LR, FLASH + resume + 1)
    execute(uc, 0x610, 0x374)
    for index, size in enumerate([28, struct.unpack_from("<I", package, 16)[0]]):
        address = uc.reg_read(UC_ARM_REG_R0)
        check(uc.reg_read(UC_ARM_REG_R1) == size, "CRC extent")
        if index:
            check(address == FLASH + 0x6000, "CRC program address")
        uc.reg_write(UC_ARM_REG_R0, zlib.crc32(uc.mem_read(address, size)))
        start = uc.reg_read(UC_ARM_REG_LR) - FLASH
        if damaged == 12:
            execute(uc, start, resume)
            break
        execute(uc, start, 0x3BF4 if index else 0x374)
    else:
        execute(uc, uc.reg_read(UC_ARM_REG_LR) - FLASH, resume)
    check(uc.reg_read(UC_ARM_REG_R0) == int(damaged is None), "validation result")


def jump(uc, offset, stop):
    uc.mem_write(uc.reg_read(UC_ARM_REG_SP) + 4, struct.pack("<I", offset))
    execute(uc, 0x68A, stop)
    check(word(uc, 0xE000ED08) == FLASH + offset + 0x100, "command VTOR")


def loader_decision(loader, package, micros, damage=None, begin=False):
    uc = cpu()
    uc.mem_write(FLASH, loader)
    uc.mem_map(TIMER & ~4095, 4096)
    uc.mem_write(TIMER, struct.pack("<I", micros))
    uc.mem_map(SIO, 4096)
    execute(uc, 0x970, 0x3CF0)
    execute(uc, 0x97A, 0x3C2E)
    execute(uc, 0x984, 0x2CE6)
    numerator, divisor = struct.unpack("<II", uc.mem_read(SIO + 0x60, 8))
    check((numerator, divisor) == (micros, 1000), "timer division")
    uc.mem_write(
        SIO + 0x70, struct.pack("<II", numerator // divisor, numerator % divisor)
    )
    if micros < 200000:
        execute(uc, 0x2CE6, 0x8E4)
        if begin:
            uc.mem_write(RAM + 0x468, struct.pack("<I", 0x40044000))
            uc.mem_map(0x40044000, 4096)
            uc.mem_write(0x40044078, struct.pack("<I", 1))
            execute(uc, 0x8E4, 0x354)
            uc.mem_write(uc.reg_read(UC_ARM_REG_R0), b"B")
            execute(uc, 0x904, 0x4168)
            dispatch = (
                0x910
                + 2 * uc.mem_read(FLASH + 0x910 + uc.reg_read(UC_ARM_REG_R0), 1)[0]
            )
            execute(uc, dispatch, 0x988)
            check(uc.mem_read(RAM + 0x933, 1) == b"\x01", "Begin latch")
            uc.ctl_flush_tb()
            uc.mem_write(TIMER, struct.pack("<I", 3000000))
            execute(uc, 0x988, 0x8E4)
        return
    execute(uc, 0x2CE6, 0x3C88)
    execute(uc, 0x9C4, 0x610)
    validate(uc, package, damage, 0x9C8)
    if damage is None:
        execute(uc, 0x9C8, 0x9CC)
    else:
        execute(uc, 0x9C8, 0x3C88)
        execute(uc, 0xA0A, 0x8E4)


def version_reply(loader, package, expected):
    uc = cpu()
    uc.mem_write(FLASH, loader)
    uc.mem_write(FLASH + 0x5000, package)
    execute(uc, 0x6D8, 0x716)
    info = struct.unpack("<11I", uc.mem_read(uc.reg_read(UC_ARM_REG_R0), 44))
    check(info[3] == expected, "program version")
    return info[:3] + info[4:]


def handoff(loader, package):
    uc = cpu()
    uc.mem_write(FLASH, loader)
    uc.mem_write(FLASH + 0x5000, package)
    uc.mem_map(0xE000E000, 4096)
    uc.mem_map(RESET + 0x2000, 4096)
    uc.mem_write(0xE000E010, struct.pack("<I", 7))
    uc.emu_start(FLASH + 0x6D9, FLASH + 0x716, count=100)
    info = struct.unpack("<11I", uc.mem_read(uc.reg_read(UC_ARM_REG_R0), 44))
    check(
        info
        == (
            0x4B534352,
            1,
            1,
            0x01000000,
            0x5000,
            0x5000,
            0x5100,
            0x1FB000,
            4096,
            256,
            1024,
        ),
        "loader info",
    )
    check(
        zlib.crc32(package[:8] + bytes(4) + package[12:28]) == word(uc, FLASH + 0x5008),
        "seal CRC",
    )
    check(zlib.crc32(package[4096 : 4096 + 216804]) == 0x16736873, "release CRC")
    read_region(uc, 0, package[:28])
    for offset in range(0, len(package), 256):
        read_region(uc, offset, package[offset : offset + 256])
    for damage in [12, 4096, None]:
        validate(uc, package, damage)
    jump(uc, info[6], 0x4EC)
    check(
        uc.reg_read(UC_ARM_REG_R0) == uc.reg_read(UC_ARM_REG_R1) == 0, "padding vectors"
    )
    jump(uc, word(uc, FLASH + 0x500C), 0x61F6)
    check(uc.reg_read(UC_ARM_REG_SP) == RAM + 0x42000, "command MSP")
    print(
        "Loader validation accepted stock, rejected seal and program damage. Jump 0x5100 read zero vectors, 0x6000 reached stock reset."
    )
    uc.mem_write(0xE000E010, struct.pack("<I", 7))
    uc.mem_write(RESET + 0x2000, bytes(4))
    uc.mem_write(0xE000E180, bytes(4))
    uc.mem_write(0xE000E280, bytes(4))
    uc.emu_start(FLASH + 0x9CD, FLASH + 0x61F6, count=100)
    check(uc.reg_read(UC_ARM_REG_PC) == FLASH + 0x61F6, "stock reset address")
    check(uc.reg_read(UC_ARM_REG_SP) == RAM + 0x42000, "stock MSP")
    check(word(uc, 0xE000ED08) == FLASH + 0x6100, "VTOR")
    check(word(uc, 0xE000E010) == 6, "SysTick still enabled")
    check(word(uc, 0xE000E180) == word(uc, 0xE000E280) == 0xFFFFFFFF, "interrupt state")
    check(uc.reg_read(UC_ARM_REG_PRIMASK) == 0, "loader PRIMASK")
    mask = word(uc, RESET + 0x2000) & 0x1FFFFFF
    check(mask == MASK, "loader reset mask")
    print(
        f"Loader info {info!r}, reset mask {mask:#x}, PRIMASK {uc.reg_read(UC_ARM_REG_PRIMASK)}"
    )
    return mask


def slot(cmd, device, payload=b""):
    prefix = bytes([cmd, device, len(payload)])
    crc = 0
    for byte in prefix + b"\0" + payload:
        crc ^= byte
        for _ in range(8):
            crc = ((crc << 1) ^ (7 if crc & 128 else 0)) & 255
    return b"\x22\x03" + (prefix + bytes([crc]) + payload).ljust(32, b"\0")


class Replay:
    def __init__(self, mask, fault, right):
        self.fault = fault
        self.right = right
        self.reg = {
            RESET: mask,
            WD: 0,
            WD + 0x1C: 0,
            WD + 8: int(fault == "watchdog"),
            CLK + 0x30: 2,
            CLK + 0x34: 256,
            CLK + 0x38: 4,
            CLK + 0x44: 2,
            0x40024004: 0 if fault == "crystal" else 1 << 31,
            USB: 0x80000001,
            USB + 4: 4,
            USB + 8: 100,
            USB + 12: 0x55000,
        }
        self.ticks = self.pins = self.writes = 0
        self.selected = None
        self.tx = bytearray()
        self.reply = b"\x02\x82"
        self.pending = []
        self.rows = []
        self.pages = []
        self.strips = []
        self.loads = []

    def expire(self, loader, fault):
        check(self.reg[WD] == 0x47000000, "watchdog not armed")
        check(self.reg[0x40012008] == 0x1FFFC, "watchdog reset selection")
        check(self.reg[WD + 4] // 2 == 2000000, "watchdog timeout")
        marker = self.reg[WD + 0x1C]
        check(
            marker
            == int.from_bytes(b"DFY0" if self.reg[WD + 8] else b"DFY1", "little"),
            "retry marker",
        )
        loader_decision(loader, self.package, 200000)
        restart = Replay(MASK, fault, self.right)
        restart.reg[WD + 8] = 1
        restart.reg[WD + 0x1C] = marker
        return restart

    def finish(self):
        data = bytes(self.tx)
        if self.selected == 19:
            self.pages.append(data)
        elif data == b"\x02\x01":
            self.reply = b"\x02\x80"
            self.grant = True
        elif data == b"\x02\x02":
            self.reply = self.pending.pop(0)
        elif data.startswith(b"\x22\x03"):
            cmd = data[2]
            check(
                data == slot(cmd, 1 + self.right, data[6 : 6 + data[4]]), "half packet"
            )
            if cmd in (1, 2):
                self.pending.append(slot(cmd, 5))
            elif cmd == 10:
                self.rows.append(data[6:11])
                if len(self.rows) == 1:
                    self.pending.extend(
                        [
                            slot(52, 5, bytes([1, 0, 0, 0])),
                            slot(20, 5, bytes([255] * 4)),
                            slot(23, 5, bytes([0, 1, 2, 3, 4])),
                            slot(21, 5, bytes.fromhex("f5924724000000000000")),
                        ]
                    )
            else:
                raise ValueError("unexpected command")
            self.grant = False
            self.reply = b"\x02\x80"
        else:
            check(data in (b"\xff" * 2, b"\xff" * 34), "unexpected SPI transaction")
            if not self.grant:
                self.reply = bytes([2, 0x85 if self.pending else 0x82])
        self.selected = None

    def read(self, uc, offset, size, base):
        addr = base + offset
        check(size == 4, "unaligned register read")
        if addr == RESET + 8:
            return 0x1FFFFFF & ~self.reg[RESET]
        if addr == TIMER:
            if self.fault != "stopped":
                self.ticks += 1
            return (self.ticks - 18000) & 0xFFFFFFFF
        if addr == SIO + 4:
            pressed = 15000 <= self.ticks < 30000 and not (self.pins & 256)
            return (self.right << 25) | (255 - pressed)
        if addr == SPI + 12:
            return 2 | (4 if self.received < len(self.tx) else 0)
        if addr == SPI + 8:
            i = self.received
            self.received += 1
            return self.reply[i] if self.selected == 21 and i < len(self.reply) else 255
        if addr == PIO + 4:
            return 1 << 24
        return self.reg[addr]

    def write(self, uc, offset, size, value, base):
        addr = base + offset
        check(
            size == 4 and uc.reg_read(UC_ARM_REG_PRIMASK) == 1,
            "unmasked register write",
        )
        self.writes += 1
        self.reg[addr] = value
        if addr == CLK + 0x303C and self.fault != "reference":
            self.reg[CLK + 0x44] = 1
        elif addr == CLK + 0x3C and value == 1 and self.fault != "system":
            self.reg[CLK + 0x44] = 2
        elif addr == RESET + 0x2000:
            self.reg[RESET] |= value
            if value == 1 << 13:
                self.reg[USB] = 0
        elif addr == RESET + 0x3000:
            blocked = {"reset": 1 << 13, "io": 1 << 5, "spi": 1 << 16}.get(
                self.fault, 0
            )
            self.reg[RESET] &= ~(value & ~blocked)
        elif addr in (SYS + 4, USB + 4) and value == 12:
            pll = addr - 4
            check(self.reg[pll + 8] == 100, "PLL multiplier")
            if self.fault != ("sys_pll" if pll == SYS else "usb_pll"):
                self.reg[pll] |= 1 << 31
        elif addr == WD + 0x2C and self.fault != "tick":
            self.reg[addr] |= 1 << 10
        elif addr == WD + 4:
            check(value == 4000000, "watchdog load")
            self.loads.append(self.ticks)
            if len(self.loads) == 2:
                uc.emu_stop()
        elif addr == SIO + 24:
            self.pins &= ~value
            if value in (1 << 19, 1 << 21):
                check(self.selected is None, "both SPI devices selected")
                self.selected = value.bit_length() - 1
                self.tx.clear()
                self.received = 0
        elif addr == SIO + 20:
            self.pins |= value
            if self.selected and value == 1 << self.selected:
                self.finish()
        elif addr == SPI + 8:
            check(self.selected is not None, "write outside chip select")
            self.tx.append(value)
        elif addr in (DMA + 12, DMA + 76, DMA + 140):
            channel = addr - 12
            self.reg[channel + 8] = 0
            if channel == DMA:
                self.tx.extend(uc.mem_read(self.reg[channel], 200))
            elif channel == DMA + 128:
                self.strips.append(bytes(uc.mem_read(self.reg[channel], 212)))

    def stopped(self, uc, halt, reason):
        writes = self.writes
        sp = uc.reg_read(UC_ARM_REG_SP)
        uc.emu_start(halt, FLASH, count=128)
        check(uc.reg_read(UC_ARM_REG_PC) == halt + 1, "stop loop escaped")
        check(uc.reg_read(UC_ARM_REG_R0) == reason, f"wrong stop reason for {reason}")
        check(uc.reg_read(UC_ARM_REG_PRIMASK) == 1, "interrupts enabled at stop")
        check(
            uc.reg_read(UC_ARM_REG_SP) == sp and self.writes == writes,
            "stop side effects",
        )

    def exceptions(self, uc, halt, panic):
        context = uc.context_save()
        writes = self.writes
        table = word(uc, 0xE000ED08)
        for number in [2, 3, 11, *range(14, 48), 0]:
            target = word(uc, table + number * 4) if number else panic
            uc.reg_write(UC_ARM_REG_IPSR, number)
            uc.reg_write(UC_ARM_REG_PRIMASK, 0)
            uc.reg_write(UC_ARM_REG_LR, 0xFFFFFFF9)
            uc.reg_write(UC_ARM_REG_SP, RAM + 0x3C000)
            uc.ctl_flush_tb()
            uc.emu_start(target, halt - 1, count=16)
            check(uc.reg_read(UC_ARM_REG_PC) == halt - 1, "handler missed stop")
            self.stopped(uc, halt, 64 + number if number else 255)
            check(uc.reg_read(UC_ARM_REG_SP) == RAM + 0x3C000, "handler stack")
            check(self.writes == writes, "handler touched peripherals")
            self.handler_count += 1
        uc.context_restore(context)
        uc.ctl_flush_tb()

    def start(self, loader, elf, inject, strip, command):
        self.grant = False
        self.handler_count = 0
        uc = cpu()
        entry, ph = struct.unpack_from("<II", elf, 24)
        (bss,) = struct.unpack_from("<I", elf, ph + 32 + 20)
        uc.mem_write(RAM, b"\xa5" * 0x42000)
        uc.mem_write(FLASH, loader)
        metadata = metadata_for(elf)
        run, halt, panic = struct.unpack_from("<III", metadata, 192)
        self.package = build(elf, metadata, 37, strip)
        validate(uc, self.package)
        uc.mem_map(0xE000E000, 4096)
        uc.mem_map(RESET + 0x2000, 4096)
        uc.reg_write(UC_ARM_REG_SP, RAM + 0x41000)
        if command:
            jump(uc, 0x6000, (entry & ~1) - FLASH)
        else:
            execute(uc, 0x9CC, (entry & ~1) - FLASH)
        check(word(uc, 0xE000ED08) == FLASH + 0x6100, "application vectors")
        check(uc.reg_read(UC_ARM_REG_SP) == RAM + 0x40000, "inspection MSP")
        check(word(uc, RESET + 0x2000) & 0x1FFFFFF == MASK, "inspection reset mask")
        uc.mem_unmap(RESET + 0x2000, 4096)
        for base, size in [
            (0x40000000, 0x60000),
            (SIO, 4096),
            (DMA, 4096),
            (PIO, 4096),
        ]:
            uc.mmio_map(base, size, self.read, base, self.write, base)
        uc.mem_protect(0x2003B000, 4096, 0)
        if inject:
            self.exceptions(uc, halt, panic)
        branch = run - 1
        startup_limit = 4 * (bss // 4) + 20
        uc.emu_start(entry, branch, count=startup_limit)
        check(uc.reg_read(UC_ARM_REG_PC) == branch, "startup loop")
        check(
            (uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)) == (37, strip),
            "packaged LED settings",
        )
        check(uc.reg_read(UC_ARM_REG_SP) == RAM + 0x40000, "startup SP")
        check(uc.reg_read(UC_ARM_REG_PRIMASK) == 1, "startup interrupts")
        check(uc.mem_read(RAM, 192) == b"\xa5" * 192, "reserved RAM")
        check(uc.mem_read(RAM + 192, bss) == bytes(bss), "dirty BSS")
        check(uc.mem_read(RAM + 192 + bss, 32) == b"\xa5" * 32, "BSS overrun")
        return uc, run, halt, panic

    def run(self, loader, elf, expected, inject=False, strip=0, command=False):
        uc, run, halt, panic = self.start(loader, elf, inject, strip, command)
        uc.emu_start(run, halt - 1, count=30000000)
        if expected:
            check(uc.reg_read(UC_ARM_REG_PC) == halt - 1, f"{self.fault} missed stop")
            self.stopped(uc, halt, expected)
            check(not self.pages and not self.rows, "failure sent traffic")
            check(len(self.loads) == int(expected == 8), "watchdog order")
            if expected == 1:
                check(not self.writes, "handoff failure wrote registers")
            return
        check(
            len(self.loads) == 2 and 100000 <= self.loads[1] - self.loads[0] < 110000,
            "feed interval",
        )
        check(
            self.reg[SYS + 12] == 0x54000 and self.reg[USB + 12] == 0x55000,
            "PLL output",
        )
        check(self.reg[CLK + 0x48] == 0x840, "peripheral source")
        check(
            self.rows == [bytes(5), bytes([1, 0, 0, 0, 0]), bytes(5)],
            f"unexpected rows {self.rows}",
        )
        check(self.pages[-1][:6] == bytes([80, 1, 1, 2, 3, 4]), "key LED payload")
        check(bool(self.strips) == bool(strip), "strip selection")
        check(bytes([0x52, 1, 37]) in self.pages, "current register")
        if inject:
            self.exceptions(uc, halt, panic)
        stack = uc.mem_read(0x2003C000, 16384)
        used = len(stack.lstrip(b"\xa5"))
        check(used < 16384, "stack overflow")
        print(f"right={self.right}, watchdog loads {self.loads}, stack touched {used}")


class PairedHalf(Replay):
    def __init__(self, loader, elf, right, active, peer, strip):
        super().__init__(MASK, None, right)
        self.active = right == active
        self.peer = peer
        self.limit = 0
        self.uc, self.pc, self.halt, _ = self.start(loader, elf, False, strip, False)
        self.pwm = []
        self.layer = self.matrix = 0

    def read(self, uc, offset, size, base):
        addr = base + offset
        if addr == SIO + 4:
            pressed = (
                self.active and 50000 <= self.ticks < 70000 and not self.pins & 256
            )
            return (self.right << 25) | (255 - pressed)
        value = super().read(uc, offset, size, base)
        if addr == TIMER and self.ticks >= self.limit:
            uc.emu_stop()
        return value

    def advance(self, end):
        self.limit = end
        self.uc.emu_start(self.pc, self.halt - 1, count=200000)
        self.pc = self.uc.reg_read(UC_ARM_REG_PC) | 1
        check(
            self.ticks == end, f"stalled at {self.pc:#x} tick {self.ticks} wanted {end}"
        )

    def finish(self):
        if self.selected == 19:
            if self.tx[:2] == bytes([80, 1]):
                check(len(self.tx) == 200, "partial PWM frame")
                self.pwm.append((self.ticks, bytes(self.tx[2:6])))
            return super().finish()
        self.peer.stdin.write(
            struct.pack("<IBB", self.ticks // 1000, self.right, len(self.tx)) + self.tx
        )
        self.peer.stdin.flush()
        self.layer, length, self.matrix = struct.unpack(
            "<BBH", self.peer.stdout.read(4)
        )
        self.reply = self.peer.stdout.read(length)
        check(len(self.reply) == length, "short controller response")
        self.selected = None


def paired(loader, elf, binary, strip, active):
    with subprocess.Popen(
        [binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE
    ) as peer:
        boards = [
            PairedHalf(loader, elf, right, active, peer, strip)
            for right in [False, True]
        ]
        for time in range(100, 95001, 100):
            for board in boards:
                board.advance(time)
            if time in [45000, 65000, 90000]:
                held = time == 65000
                colour = bytes([0, 255, 0, 0] if held else [255, 0, 0, 0])
                for board in boards:
                    check(
                        board.matrix == int(held) << (15 * active)
                        and board.layer == held,
                        "controller layer or keys",
                    )
                    check(
                        board.pwm[-1][1] == colour,
                        f"layer frame at {time}: {board.pwm}",
                    )
                    if strip:
                        expected = 0x40000000 if held else 0x00400000
                        check(
                            board.strips[-1] == struct.pack("<I", expected) * 53,
                            "strip frame",
                        )
        peer.stdin.close()
        check(peer.wait(timeout=5) == 0, "controller failed")
        for board in boards:
            changes = [(t, c) for t, c in board.pwm if t >= 45000]
            check(len(changes) == 2, f"unexpected PWM updates {changes}")
            for (t, _), edge in zip(changes, [55000, 75000]):
                check(edge <= t < edge + 5000, "late layer frame")
        print(
            f"Paired ARM press and release passed, active right={active}, strip={strip}"
        )


def recovery(loader, elf, right):
    failed = Replay(MASK, "spi", right)
    failed.run(loader, elf, 8)
    for fault, expected in [("spi", 8), (None, 0)]:
        retry = failed.expire(loader, fault)
        retry.run(loader, elf, expected)
        blocked = retry.expire(loader, None)
        blocked.run(loader, elf, 1)
        check(not blocked.loads and not blocked.writes, "reboot loop")
    cold = Replay(MASK, None, right)
    cold.run(loader, elf, 0)
    check(cold.reg[WD + 0x1C] == int.from_bytes(b"DFY1", "little"), "cold reset")


def damaged_metadata(elf):
    metadata = metadata_for(elf)
    start = elf.index(metadata)
    sh = struct.unpack_from("<I", elf, 32)[0]
    sections = struct.unpack_from("<H", elf, 48)[0]
    header = next(
        i
        for i in range(sh, sh + sections * 40, 40)
        if struct.unpack_from("<II", elf, i + 16) == (start, len(metadata))
    )
    mutations = [(start + i * 4, 1) for i in range(51)]
    mutations.extend([(header + 8, 2), (header + 12, FLASH), (header + 20, 4)])
    for pos, mask in mutations:
        data = bytearray(elf)
        original = struct.unpack_from("<I", data, pos)[0]
        struct.pack_into("<I", data, pos, original ^ mask)
        try:
            inspect(data)
        except ValueError:
            continue
        raise ValueError(f"accepted damaged metadata at {pos:#x}")
    print(f"{len(mutations)} malformed inspection records rejected")


if __name__ == "__main__":
    elf = Path(sys.argv[1]).read_bytes()
    damaged_metadata(elf)
    loader = loader_image(sys.argv[2])
    package = read_file(
        sys.argv[3], "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d"
    )
    loader_decision(loader, package, 50000, begin=True)
    loader_decision(loader, package, 199999)
    for damage in [None, 12, 4096]:
        loader_decision(loader, package, 200000, damage)
    print("Loader window, Begin latch, valid boot and two recovery decisions passed")
    mask = handoff(loader, package)
    wired = build(elf, metadata_for(elf), 37, 0)
    geometry = version_reply(loader, package, 0x01000000)
    check(version_reply(loader, wired, VERSION) == geometry, "custom geometry")
    check(
        version_reply(loader, bytes([255]) * 4096, 0xFFFFFFFF) == geometry,
        "erased geometry",
    )
    for damage in [None, 12, 4096, 4356, 4544, len(wired.rstrip(b"\0")) - 1]:
        loader_decision(loader, wired, 200000, damage)
    handler_count = 0
    for start in [mask, 0]:
        for right in [False, True]:
            for strip in [0, 64]:
                for command in [False, True]:
                    board = Replay(start, None, right)
                    board.run(loader, elf, 0, inject=True, strip=strip, command=command)
                    handler_count += board.handler_count
    failures = {
        "watchdog": 1,
        "crystal": 1,
        "reference": 2,
        "reset": 3,
        "usb_pll": 4,
        "sys_pll": 4,
        "system": 5,
        "tick": 6,
        "stopped": 6,
        "io": 7,
        "spi": 8,
    }
    for fault, expected in failures.items():
        Replay(mask, fault, False).run(loader, elf, expected)
    print(
        f"16 runtime cases, {handler_count} handler entries and {len(failures)} failures passed"
    )
    for right in [False, True]:
        recovery(loader, elf, right)
    print(
        "Both sides passed transient and repeated failure, second reset stop and cold restart"
    )
    print(
        f"Wired test package {len(wired)} bytes SHA256 {hashlib.sha256(wired).hexdigest()}"
    )
    if len(sys.argv) == 6:
        for strip in [0, 64]:
            for active in [False, True]:
                paired(loader, elf, sys.argv[5], strip, active)
    if len(sys.argv) in (5, 6):
        output = Path(sys.argv[4])
        check(
            output.suffix == ".bin" and not output.is_symlink(), "expected .bin output"
        )
        with output.open("xb") as stream:
            stream.write(wired)
