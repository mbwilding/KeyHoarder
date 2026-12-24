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
    UC_HOOK_MEM_WRITE,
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
    UC_ARM_REG_R2,
    UC_ARM_REG_R3,
    UC_ARM_REG_R4,
    UC_ARM_REG_R5,
    UC_ARM_REG_R6,
    UC_ARM_REG_R7,
    UC_ARM_REG_R11,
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
RING_SIZE = 67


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


def setup_transport(uc):
    saved = uc.context_save()
    spi = 0x20005000
    gpio = 0x50000000
    driver = word(uc, 0x3B230)
    uc.mem_map(gpio, 4096)
    uc.mem_write(driver + 0x9E, b"\1")
    uc.mem_write(driver + 0x78, b"\xff")
    uc.mem_write(word(uc, 0x3B24C), struct.pack("<I", spi + 0x100))
    uc.mem_write(LINK, struct.pack("<I", spi))
    uc.reg_write(UC_ARM_REG_R4, LINK)
    uc.reg_write(UC_ARM_REG_R5, STACK + 60)
    uc.reg_write(UC_ARM_REG_R7, spi)
    execute(uc, 0x3AF4E, 0x3B0D4)
    check(word(uc, gpio + 0x50C) == 1 << 16, "loader ready initially low")
    check(word(uc, gpio + 0x740) == 3, "loader ready pin")
    for offset in (12, 16, 20, 24):
        ring = word(uc, spi + offset)
        check(word(uc, ring + 8) == RING_SIZE, "RF queue size")
    uc.context_restore(saved)


def machine(image):
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M4)
    uc.mem_map(0, 0x40000, UC_PROT_READ | UC_PROT_EXEC)
    uc.mem_map(0x20000000, 0x8000)
    uc.mem_map(RTC, 4096)
    uc.mem_map(0xE000E000, 4096)
    uc.mem_write(RETURN, image)
    uc.reg_write(UC_ARM_REG_SP, STACK)
    return uc


def setup(image):
    uc = machine(image)
    uc.mem_write(BOOT, b"\1")
    uc.mem_write(BOOT + 16, struct.pack("<I", ALARM))
    uc.mem_write(LINK + 0x54, struct.pack("<II", BOOT, 0x3A3C5))
    setup_transport(uc)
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


def command(uc, data, start=0):
    context = uc.context_save()
    uc.reg_write(UC_ARM_REG_R0, LINK)
    uc.reg_write(UC_ARM_REG_R1, 1)
    uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
    execute(uc, 0x3939C, RETURN)
    spi = word(uc, LINK)
    ring, lock = word(uc, spi + 16), word(uc, spi + 28)
    buffer = word(uc, ring + 4)
    uc.mem_write(spi + 36, b"\1")
    n = len(data)
    remaining = RING_SIZE - start
    indices = (start, (start + n) % RING_SIZE, n, RING_SIZE - 1 - n)
    uc.mem_write(ring + 10, struct.pack("<4H", *indices))
    uc.mem_write(buffer + start, data[:remaining])
    uc.mem_write(buffer, data[remaining:])
    uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
    execute(uc, 0x3A73C, 0x3A7BA if data == b"I" else 0x3A7CA)
    check(uc.mem_read(LINK + 16, n) == data, "RF loader input")
    check(word(uc, lock) == 0 and uc.mem_read(spi + 36, 1) == bytes(1), "RF release")
    check(uc.reg_read(UC_ARM_REG_R4) == int(data not in (b"B", b"I", b"F")), "RF dispatch")
    reply = None
    if data == b"I":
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


def configure_bus(uc, spis, gpio, start, stop, busy=False):
    if not busy:
        uc.mem_write(spis + 0x500, bytes(4))
    writes = []

    def record(_, access, address, size, value, user):
        if spis <= address < spis + 4096 or gpio <= address < gpio + 4096:
            writes.append((address, size, value))

    hook = uc.hook_add(UC_HOOK_MEM_WRITE, record)
    try:
        execute(uc, start, stop)
    finally:
        uc.hook_del(hook)
    if busy:
        check(not writes, "busy driver wrote SPI or GPIO")
        return
    inputs = [(gpio + 0x700 + pin * 4, 4, 0) for pin in (7, 20, 17, 15)]
    pins = ((0x508, 15), (0x510, 20), (0x50C, 7), (0x514, 17))
    select = [(spis + offset, 4, pin) for offset, pin in pins]
    relevant = [
        entry for entry in writes
        if entry[0] >= gpio or spis + 0x500 <= entry[0] <= spis + 0x514
    ]
    check(relevant == inputs + select + [(spis + 0x500, 4, 2)], "SPIS pin setup order")
    verify_bus(uc, spis, gpio)


def verify_bus(uc, spis, gpio):
    pins = struct.unpack("<4I", uc.mem_read(spis + 0x508, 16))
    check(pins == (15, 7, 20, 17), f"SCK MISO MOSI CSN {pins}")
    for pin in range(32):
        expected = 0 if pin in pins else 0xA5A5A5A5
        check(word(uc, gpio + 0x700 + 4 * pin) == expected, f"GPIO {pin}")
    check(word(uc, spis + 0x500) == 2, "SPIS0 disabled")
    check(word(uc, spis + 0x554) == 0, "SPIS0 format")
    for offset in (0x55C, 0x5C0):
        check(word(uc, spis + offset) == 255, "SPIS0 padding")


def loader_bus(image):
    uc = machine(image)
    spis, gpio = 0x40003000, 0x50000000
    for page in (spis, gpio):
        uc.mem_map(page, 0x1000)
        uc.mem_write(page, b"\xa5" * 0x1000)
    uc.reg_write(UC_ARM_REG_R2, STACK + 8)
    uc.reg_write(UC_ARM_REG_R3, STACK + 12)
    uc.reg_write(UC_ARM_REG_R4, STACK + 16)
    uc.reg_write(UC_ARM_REG_R7, LINK)
    uc.reg_write(UC_ARM_REG_R11, 0x20001000)
    configure_bus(uc, spis, gpio, 0x3ADD8, 0x3AF4E)
    print("Historical loader SPIS0 pin selection and format passed")


MONITOR_REQUESTS = tuple(bytes.fromhex(frame) for frame in (
    "4453010008004c68", "44530400080009d4", "445305000800bda2",
    "445325000800f395", "445322000800dec4", "445321000800025f",
))


def check_monitor_requests(image):
    cases = 0
    for start in range(RING_SIZE):
        for frame in MONITOR_REQUESTS:
            for n in range(1, len(frame) + 1):
                uc = setup(image)
                command(uc, frame[:n], start)
                tick(uc, WINDOW - 1, 2)
                tick(uc, WINDOW, 4)
                cases += 1
        uc = setup(image)
        offset = start
        for frame in MONITOR_REQUESTS:
            command(uc, frame, offset)
            offset = (offset + len(frame)) % RING_SIZE
        tick(uc, WINDOW - 1, 2)
        tick(uc, WINDOW, 4)
    print(f"RF loader ignored {cases} monitor prefixes and {RING_SIZE} sequences")


def replay(image, package):
    loader_bus(image)
    check_monitor_requests(image)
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
