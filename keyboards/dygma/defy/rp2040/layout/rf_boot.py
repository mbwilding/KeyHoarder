# /// script
# dependencies = ["unicorn==2.1.4"]
# ///
"""Replay the historical RF loader's startup decisions without a physical bus."""

import struct
import sys
import zlib

from check import check
from replay import FLASH, cpu, read_file, word
from unicorn import (
    UC_ARCH_ARM,
    UC_MODE_MCLASS,
    UC_MODE_THUMB,
    UC_PROT_EXEC,
    UC_PROT_READ,
    Uc,
)
from unicorn.arm_const import (
    UC_ARM_REG_LR,
    UC_ARM_REG_PC,
    UC_ARM_REG_R0,
    UC_ARM_REG_R1,
    UC_ARM_REG_R4,
    UC_ARM_REG_R5,
    UC_ARM_REG_R6,
    UC_ARM_REG_R7,
    UC_ARM_REG_SP,
    UC_CPU_ARM_CORTEX_M4,
)

RTC = 0x40011000
BOOT = 0x20004738
LINK = 0x20004A1C
ALARM = 0x20006000
STACK = 0x20007C00
RETURN = 0x39000
WINDOW = 0x2666


def firmware(path):
    data = read_file(
        path, "04373ec17bcfaecc7245f606eae028fff2db8f15b6bdedea41aba09cfae71576"
    )
    segment = 0
    code = bytearray()
    for line in data.splitlines():
        record = bytes.fromhex(line[1:].decode())
        check(sum(record) % 256 == 0 and len(record) == record[0] + 5, "HEX record")
        if record[3] == 2:
            segment = int.from_bytes(record[4:-1], "big") << 4
        elif record[3] == 4:
            segment = int.from_bytes(record[4:-1], "big") << 16
        elif record[3] == 0 and segment == 0x30000:
            check(
                int.from_bytes(record[1:3], "big") == 0x9000 + len(code),
                "loader extent",
            )
            code.extend(record[4:-1])
    check(len(code) == 0x2EC4, "historical RF loader")
    return bytes(code)


def execute(uc, start, stop, count=5000):
    uc.emu_start(start | 1, stop, count=count)
    check(
        uc.reg_read(UC_ARM_REG_PC) == stop,
        f"stopped at {uc.reg_read(UC_ARM_REG_PC):#x}, expected {stop:#x}",
    )


def setup(image):
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M4)
    uc.mem_map(0, 0x40000, UC_PROT_READ | UC_PROT_EXEC)
    uc.mem_map(0x20000000, 0x8000)
    uc.mem_map(RTC, 4096)
    uc.mem_map(0xE000E000, 4096)
    uc.mem_write(RETURN, image)
    uc.mem_write(BOOT, b"\1")
    uc.mem_write(BOOT + 16, struct.pack("<I", ALARM))
    uc.mem_write(LINK + 0x54, struct.pack("<II", BOOT, 0x3A3C5))
    uc.reg_write(UC_ARM_REG_SP, STACK)
    uc.reg_write(UC_ARM_REG_R4, LINK)
    uc.reg_write(UC_ARM_REG_R5, STACK + 60)
    uc.reg_write(UC_ARM_REG_R6, BOOT)
    uc.reg_write(UC_ARM_REG_R7, RTC)
    execute(uc, 0x3B19A, 0x3B320)
    check(word(uc, ALARM) == WINDOW and word(uc, BOOT) == 2, "RF startup timer")
    return uc


def tick(uc, now, expected):
    uc.mem_write(RTC + 0x504, struct.pack("<I", now))
    execute(uc, 0x3B19A, 0x3B320 if expected != 4 else 0x394C4, 50000)
    check(word(uc, BOOT) == expected, f"RF loader state {expected}")
    if expected == 4:
        check(
            uc.mem_read(uc.reg_read(UC_ARM_REG_R0), 8) == struct.pack("<II", 6, 0x1000),
            "MBR request",
        )


def command(uc, byte):
    context = uc.context_save()
    uc.reg_write(UC_ARM_REG_R0, LINK)
    uc.reg_write(UC_ARM_REG_R1, 1)
    uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
    execute(uc, 0x3939C, RETURN)
    uc.mem_write(LINK + 16, byte)
    uc.mem_write(LINK + 0x50, b"\1\0")
    uc.reg_write(UC_ARM_REG_R4, 0)
    uc.reg_write(UC_ARM_REG_SP, STACK - 96)
    execute(uc, 0x3A74A, 0x3A7BA if byte == b"I" else 0x3A7CA)
    reply = None
    if byte == b"I":
        check(uc.reg_read(UC_ARM_REG_R1) == 44, "RF loader response length")
        reply = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R0), 44))
    uc.context_restore(context)
    return reply


def scanner_decision(package, reply, expected):
    uc = cpu()
    base = FLASH + 0x5000
    uc.mem_write(base, package)
    uc.mem_write(0x20002E98, reply)
    uc.reg_write(UC_ARM_REG_R4, 0x2000B6F5)
    uc.reg_write(UC_ARM_REG_R6, 0x20002E98)
    execute(uc, base + 0x14B8E, base + 0x14702)
    check(uc.mem_read(0x2000B6F5, 1) == bytes([expected]), "scanner version decision")


def check_image(uc, package, damage):
    app = bytearray(package[0x21A60:0x31924])
    uc.mem_write(0x3004, struct.pack("<II", 0x51B1E5DB, 0x1C000))
    seal = bytearray(
        struct.pack("<7I", 1, 28, 0, 0x1C000, len(app), zlib.crc32(app), 0x10300)
    )
    struct.pack_into("<I", seal, 8, zlib.crc32(seal))
    if damage == "seal":
        seal[8] ^= 1
    elif damage == "program":
        app[-1] ^= 1
    uc.mem_write(0x3D000, bytes(seal))
    uc.mem_write(0x1C000, bytes(app))
    uc.reg_write(UC_ARM_REG_R0, 0x3D000)
    uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
    execute(uc, 0x399A0, RETURN, 1000000)
    check(uc.reg_read(UC_ARM_REG_R0) == int(damage is not None), "RF validation")
    reply = command(uc, b"I")
    version = 0xFFFFFFFF if damage == "seal" else 0x10300
    check(
        struct.unpack("<11I", reply)
        == (0x57474652, 1, 1, version, 0x1000, 0x1C000, 0x3D000, 0x38000, 4096, 4, 128),
        "RF info",
    )
    scanner_decision(package, reply, 7 if damage == "seal" else 17)


def replay(image, package):
    for connected in (False, True):
        uc = setup(image)
        if connected:
            uc.mem_write(LINK + 13, b"\1")
        tick(uc, WINDOW - 1, 2)
        tick(uc, WINDOW, 4)
    for damage in (None, "program", "seal"):
        uc = setup(image)
        command(uc, b"B")
        tick(uc, 1, 3)
        check_image(uc, package, damage)
        tick(uc, WINDOW + 1, 3)
        if damage is None:
            command(uc, b"F")
            tick(uc, WINDOW + 2, 4)
    print(
        "RF loader waited for Finish only after Begin. Seal and program checks passed."
    )


if __name__ == "__main__":
    release = read_file(
        sys.argv[2], "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d"
    )
    replay(firmware(sys.argv[1]), release)
