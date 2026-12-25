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
    UC_HOOK_CODE,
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
    UC_ARM_REG_R3,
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
KEY_LED_CURRENT = 12
STRIP_LIMIT = 4
FULL = 255


def key_current(strip):
    return {64: 37, FULL: 255}.get(strip, KEY_LED_CURRENT)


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


def execute(uc, start, stop, count=200):
    uc.emu_start(FLASH + (start | 1), FLASH + stop, count=count)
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


HISTORICAL_VALIDATOR = (0x610, 0x374, 0x3BF4)
SERVICE_VALIDATOR = (0x5D0, 0x324, 0x3BEC)


def validate(uc, package, damaged=None, resume=0, written=256, validator=HISTORICAL_VALIDATOR):
    entry, crc, log = validator
    data = bytearray(package)
    data[written:256] = b"\xff" * (256 - written)
    if damaged == "erased":
        data[:4096] = bytes([255]) * 4096
    elif damaged is not None:
        data[damaged] ^= 1
    uc.mem_write(FLASH + 0x5000, bytes(data))
    uc.reg_write(UC_ARM_REG_LR, FLASH + resume + 1)
    execute(uc, entry, crc)
    for index, size in enumerate([28, struct.unpack_from("<I", package, 16)[0]]):
        address = uc.reg_read(UC_ARM_REG_R0)
        check(uc.reg_read(UC_ARM_REG_R1) == size, "CRC extent")
        if index:
            check(address == FLASH + 0x6000, "CRC program address")
        uc.reg_write(UC_ARM_REG_R0, zlib.crc32(uc.mem_read(address, size)))
        start = uc.reg_read(UC_ARM_REG_LR) - FLASH
        if damaged in (12, "erased") or written < 28:
            execute(uc, start, resume)
            break
        execute(uc, start, log if index else crc)
    else:
        execute(uc, uc.reg_read(UC_ARM_REG_LR) - FLASH, resume)
    accepted = damaged is None and written >= 28
    check(uc.reg_read(UC_ARM_REG_R0) == int(accepted), "validation result")


def service_loader(archive, images):
    from zipfile import ZipFile

    with ZipFile(archive) as bundle:
        info = bundle.getinfo("Sides loader Defy/Defy_bldr_upgrade_v0.1.1/keyscanner.bin")
        check(info.file_size == 140800, "unexpected service image size")
        data = bundle.read(info)
    check(hashlib.sha256(data).hexdigest() ==
          "417373f0b95723725dea3fc69fe90fb138c9a0d71d3b3e42fb3187656f7f4feb",
          "unknown service scanner")
    uc = cpu()
    uc.mem_write(FLASH, data[0x184C8:0x184C8 + 0x49D0])
    for path in images:
        package = Path(path).read_bytes()
        length = struct.unpack_from("<I", package, 16)[0]
        check(0 < length <= len(package) - 4096, "service validation extent")
        for written in range(257):
            validate(uc, package, written=written, validator=SERVICE_VALIDATOR)
        for damage in ("erased", 12, 4096, 4356, 4096 + length - 1):
            validate(uc, package, damage, validator=SERVICE_VALIDATOR)
        print(f"{path}: service loader checked 257 seal lengths and five damaged images")


def interrupted_seal(loader, package):
    uc = cpu()
    uc.mem_write(FLASH, loader)
    for written in range(257):
        validate(uc, package, written=written)
    print("Loader rejected all 28 incomplete seals and accepted 229 complete seals")


def jump(uc, offset, stop):
    uc.mem_write(uc.reg_read(UC_ARM_REG_SP) + 4, struct.pack("<I", offset))
    execute(uc, 0x68A, stop)
    check(word(uc, 0xE000ED08) == FLASH + offset + 0x100, "command VTOR")


def loader_timer(uc, start, micros):
    uc.mem_write(TIMER, struct.pack("<I", micros))
    execute(uc, start, 0x2CE6)
    numerator, divisor = struct.unpack("<II", uc.mem_read(SIO + 0x60, 8))
    check((numerator, divisor) == (micros, 1000), "timer division")
    uc.mem_write(
        SIO + 0x70, struct.pack("<II", numerator // divisor, numerator % divisor)
    )


def loader_command(uc, command, resume=0x988):
    execute(uc, 0x8E4, 0x354)
    check(uc.reg_read(UC_ARM_REG_R1) == 1, "loader command size")
    uc.mem_write(uc.reg_read(UC_ARM_REG_R0), command)
    execute(uc, 0x904, 0x4168)
    dispatch = 0x910 + 2 * uc.mem_read(FLASH + 0x910 + uc.reg_read(UC_ARM_REG_R0), 1)[0]
    uc.ctl_flush_tb()
    execute(uc, dispatch, resume)
    uc.ctl_flush_tb()


def loader_lighting(loader):
    uc = cpu()
    uc.mem_write(FLASH, loader)
    uc.mem_map(SIO, 4096)
    execute(uc, 0x3C2E, 0xD9C)
    check(uc.reg_read(UC_ARM_REG_R0) == 15, "loader LED enable pin")
    execute(uc, 0x3C36, 0x3C44)
    check(word(uc, SIO + 36) == word(uc, SIO + 20) == 1 << 15, "loader enable high")
    writes = []
    for index in range(325):
        execute(uc, 0x3C44 if index == 0 else 0x3C1E, 0x3E04)
        check(uc.reg_read(UC_ARM_REG_R2) == 3, "loader register length")
        writes.append(bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 3)))
    execute(uc, 0x3C1E, 0x3C84)
    check(writes[:161] == [bytes([80, i, 0]) for i in range(1, 162)], "loader PWM")
    check(
        writes[161:322] == [bytes([81, i, 255]) for i in range(1, 162)],
        "loader scaling",
    )
    check(
        writes[322:] == [b"\x52\x02\x80", b"\x52\x01\xff", b"\x52\x00\x29"],
        "loader settings",
    )

    for command in (b"E", b"W"):
        uc = cpu()
        uc.mem_write(FLASH, loader)
        uc.mem_write(RAM + 0x468, struct.pack("<I", 0x40044000))
        uc.mem_map(0x40044000, 4096)
        uc.mem_write(0x40044078, struct.pack("<I", 1))
        execute(uc, 0x8E4, 0x354)
        uc.mem_write(uc.reg_read(UC_ARM_REG_R0), command)
        execute(uc, 0x904, 0x4168)
        index = uc.reg_read(UC_ARM_REG_R0)
        dispatch = 0x910 + 2 * loader[0x910 + index]
        execute(uc, dispatch, 0x39A0)
        check(uc.mem_read(RAM + 0x932, 1) == b"\x01", "loader pulse enabled")
        for rising, target in [(False, 0x7E8), (True, 0x72C)]:
            uc.mem_write(word(uc, FLASH + 0x8DC), bytes([rising]))
            execute(uc, 0x92A, target)
            check(uc.reg_read(UC_ARM_REG_R0) == 0x80000080, "loader pulse channels")


def loader_decision(loader, package, micros, damage=None, begin=False, finish_at=None):
    uc = cpu()
    uc.mem_write(FLASH, loader)
    uc.mem_map(TIMER & ~4095, 4096)
    uc.mem_map(SIO, 4096)
    execute(uc, 0x970, 0x3CF0)
    execute(uc, 0x97A, 0x3C2E)
    loader_timer(uc, 0x984, micros)
    if micros < 200000:
        execute(uc, 0x2CE6, 0x8E4)
        if not begin:
            return
        uc.mem_write(RAM + 0x468, struct.pack("<I", 0x40044000))
        uc.mem_map(0x40044000, 4096)
        uc.mem_write(0x40044078, struct.pack("<I", 1))
        loader_command(uc, b"B")
        check(uc.mem_read(RAM + 0x933, 1) == b"\x01", "Begin latch")
        uc.mem_write(TIMER, struct.pack("<I", finish_at or 3000000))
        execute(uc, 0x988, 0x8E4)
        if finish_at is None:
            return
        loader_command(uc, b"F")
        check(uc.mem_read(RAM + 0x932, 2) == bytes(2), "Finish clears latch")
        loader_timer(uc, 0x988, finish_at)
        if finish_at < 200000:
            execute(uc, 0x2CE6, 0x8E4)
            return
    execute(uc, 0x2CE6, 0x3C88)
    execute(uc, 0x9C4, 0x610)
    validate(uc, package, damage, 0x9C8)
    if damage is None:
        execute(uc, 0x9C8, 0x9CC)
        if finish_at is not None:
            uc.mem_map(0xE000E000, 4096)
            uc.mem_map(RESET + 0x2000, 4096)
            stack, entry = struct.unpack_from("<II", package, 0x1100)
            execute(uc, 0x9CC, (entry & ~1) - FLASH)
            check(uc.reg_read(UC_ARM_REG_SP) == stack, "Finish MSP")
            check(word(uc, 0xE000ED08) == FLASH + 0x6100, "Finish VTOR")
    else:
        execute(uc, 0x9C8, 0x3C88)
        execute(uc, 0xA0A, 0x8E4)
        if finish_at is not None:
            loader_command(uc, b"B", 0x9E8)
            check(uc.mem_read(RAM + 0x933, 1) == b"\x01", "recovery Begin")
            uc.mem_write(FLASH + 0x5000, package)
            execute(uc, 0x9E8, 0x8E4)
            loader_command(uc, b"F", 0x9E8)
            check(uc.mem_read(RAM + 0x932, 2) == bytes(2), "recovery Finish")
            execute(uc, 0x9E8, 0x8E4)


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
    sector = 0x101FF000
    uc.mem_map(sector, 4096, UC_PROT_READ)
    data = struct.pack("<1024I", *range(1024))
    uc.mem_write(sector, data)
    for offset in range(0, len(data), 256):
        read_region(uc, sector - FLASH - 0x5000 + offset, data[offset : offset + 256])
    print("Loader read all 16 simulated pairing pages")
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


def stock_pipe_events(package, pipe):
    base = FLASH + 0x5000
    uc = cpu()
    uc.mem_write(base, package)
    handles = 0x2000B4E0
    handle = handles + (pipe - 1) * 24
    for i in range(7):
        buffers = [RAM + 0x200 + 32 * (3 * i + j) for j in range(3)]
        for buffer in buffers:
            uc.mem_write(buffer + 8, struct.pack("<5H", 257, 0, 0, 0, 256))
        uc.mem_write(
            handles + i * 24,
            struct.pack("<5I", base + 0x219C0 + i * 12, int(i == pipe - 1), *buffers),
        )
    uc.mem_write(RAM + 0x24, struct.pack("<I", base + 0x15179))

    def skip(uc, address, size, _):
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    for address in (base + 0x33D4, base + 0x56B8, base + 0xA964):
        uc.hook_add(UC_HOOK_CODE, skip, begin=address, end=address)

    def dispatch(command, value):
        uc.mem_write(RAM + 0x102, struct.pack("<H", command))
        uc.mem_write(RAM + 0x10C, struct.pack("<H", value))
        uc.reg_write(UC_ARM_REG_R0, RAM)
        uc.reg_write(UC_ARM_REG_R1, 1)
        uc.reg_write(UC_ARM_REG_R2, RAM + 0x100)
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        execute(uc, 0x5000 + 0x1310C, 0, count=500)

    for command in (0x4012, 0x4011, 0x4013, 0x4001):
        dispatch(command, pipe)
        if command == 0x4001:
            check(uc.mem_read(handle + 4, 2) == bytes(2), "stock restart cleared pipe")
            check(uc.mem_read(RAM, 2) == b"\x01\x01", "stock restart queued startup")
            continue
        check(uc.mem_read(0x2000B6EE, 1)[0] == (command != 0x4013), "stock link event")
        check(uc.mem_read(handle + 5, 1)[0] == (command == 0x4011), "stock read flag")
        if command == 0x4011:
            uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
            execute(uc, 0x5000 + 0x14480, 0)
            check(uc.reg_read(UC_ARM_REG_R0) == handle, "stock selected read pipe")
            check(uc.mem_read(handle + 5, 1)[0] == 0, "stock consumed read flag")
            tx = word(uc, handle + 16)
            uc.mem_write(tx + 12, struct.pack("<3H", 11, 11, 245))
            uc.mem_write(handle + 20, struct.pack("<H", 11))
            uc.mem_write(RAM, bytes([2, 0x10]))
            uc.mem_write(RAM + 0x18, struct.pack("<I", handle))
            for status, queued in [(2, 11), (0, 0)]:
                dispatch(0x8002, status)
                check(
                    uc.mem_read(tx + 14, 2) == struct.pack("<H", queued),
                    "stock TX queue",
                )
                check(
                    uc.mem_read(handle + 20, 2) == struct.pack("<H", queued),
                    "stock TX acknowledgement",
                )


def copy_memory(uc, address, size, _):
    source = uc.reg_read(UC_ARM_REG_R1)
    length = uc.reg_read(UC_ARM_REG_R2)
    uc.mem_write(uc.reg_read(UC_ARM_REG_R0), bytes(uc.mem_read(source, length)))
    uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))


def ring(address, n):
    return struct.pack("<II6H", 0, address, 257, 0, n, n, 256 - n, 256)


def stock_radio_spi(package):
    base = FLASH + 0x5000
    uc = cpu()
    uc.mem_write(base, package)
    link = RAM + 0x10000
    for i in range(4):
        buffer = link + (i + 1) * 0x200
        uc.mem_write(link + 0x10 + i * 4, struct.pack("<I", buffer))
        uc.mem_write(buffer, ring(buffer + 32, 0))
    tx, rx = word(uc, link + 0x1C), word(uc, link + 0x10)
    wire = bytes.fromhex("445319020c00785634120b21")
    reply = bytes.fromhex("445302800a000000930a")
    uc.mem_write(tx, ring(tx + 32, len(wire)))
    uc.mem_write(tx + 32, wire)
    uc.mem_write(link, bytes([1, 1]))
    uc.mem_write(link + 8, bytes([1, 1]))
    uc.mem_write(link + 0x20, bytes([72]))
    writes = []
    ready = False

    def io(uc, addr, size, _):
        offset = addr - base
        buf, n = uc.reg_read(UC_ARM_REG_R1), uc.reg_read(UC_ARM_REG_R2)
        if offset in (0x3338, 0x3230):
            writes.append(bytes(uc.mem_read(buf, n)))
            if offset == 0x3338:
                uc.mem_write(uc.reg_read(UC_ARM_REG_R3), bytes([2, status]))
        elif offset == 0x32EC:
            check(n == 2, "stock SPI header length")
            uc.mem_write(buf, bytes([len(reply) + 2 if status == 3 else 2, status]))
        elif offset == 0x32B4:
            check(n == len(reply), "stock SPI body length")
            uc.mem_write(buf, reply)
        elif offset == 0x3B94:
            uc.mem_write(buf, bytes([ready]))
        uc.reg_write(UC_ARM_REG_R0, 0)
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    for offset in (
        0x31B8,
        0x31FC,
        0x3338,
        0x3230,
        0x32EC,
        0x32B4,
        0x3228,
        0x33D4,
        0x3B94,
    ):
        uc.hook_add(UC_HOOK_CODE, io, begin=base + offset, end=base + offset)
    uc.hook_add(UC_HOOK_CODE, copy_memory, begin=base + 0xA970, end=base + 0xA970)

    def advance(expected):
        uc.reg_write(UC_ARM_REG_R0, link)
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        execute(uc, 0x5000 + 0x12DBC, 0, 1000)
        check(uc.mem_read(link, 1)[0] == expected, f"stock SPI state {expected}")

    for status, step in [
        (0, 3),
        (0x82, 4),
        (0x82, 5),
        (0x80, 6),
        (0x80, 7),
        (0, 8),
        (0x83, 9),
        (0x82, 1),
    ]:
        advance(step)
    check(writes == [bytes([2, 1]), bytes([14, 3]), wire], "stock SPI write")
    advance(1)
    ready = True
    advance(9)
    for status, step in [(0x85, 10), (0x85, 11), (3, 12), (0, 1)]:
        advance(step)
    check(writes[-1] == bytes([2, 2]), "stock SPI receive request")
    check(uc.mem_read(rx + 10, 2) == bytes([2, 0]), "stock stripped SPI header")
    check(uc.mem_read(rx + 34, len(reply)) == reply, "stock SPI read")


def stock_brightness(package):
    base = FLASH + 0x5000
    uc = cpu()
    uc.mem_write(base, package)

    def rom(uc, addr, size, _):
        op = addr - base
        a, b = uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)
        x, y = struct.unpack("<ff", struct.pack("<II", a, b))
        if op == 0xA666:
            value = float(a)
        elif op == 0xA58E:
            value = x - y
        elif op == 0xA594:
            value = x + y
        elif op == 0xA59A:
            value = x / y
        else:
            value = x * y
        uc.reg_write(UC_ARM_REG_R0, struct.unpack("<I", struct.pack("<f", value))[0])
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    for offset in (0xA666, 0xA58E, 0xA594, 0xA59A, 0xA5C2):
        uc.hook_add(UC_HOOK_CODE, rom, begin=base + offset, end=base + offset)
    for keys in range(256):
        strip = 255 - keys
        uc.mem_write(RAM + 0x3000, bytes([20, 5, 4, 0, keys, strip, 0, 1]))
        uc.reg_write(UC_ARM_REG_R1, RAM + 0x3000)
        uc.reg_write(UC_ARM_REG_LR, base + 1)
        execute(uc, 0x15418, 0x5000, 400)
        factors = struct.unpack("<ff", uc.mem_read(RAM + 0x29A4, 8))
        for actual, expected in zip(factors, (keys * 0.8 / 255, strip * 0.5 / 255)):
            check(
                abs(actual - expected) < 1e-7,
                f"stock brightness {keys=} {strip=} {actual=}",
            )
    print("Stock brightness command passed all 256 levels, keys 80%, strip 50%")


def stock_strip_power(package):
    uc = cpu()
    uc.mem_write(FLASH + 0x5000, package)
    uc.mem_map(SIO, 4096)
    uc.mem_map(0x40014000, 4096)
    uc.mem_map(0x4001C000, 8192)
    uc.reg_write(UC_ARM_REG_R0, RAM)
    execute(uc, 0x5000 + 0xBE9C, 0x5000 + 0x1D28)
    check(uc.reg_read(UC_ARM_REG_R0) == 16, "stock GPIO allocation")
    uc.reg_write(UC_ARM_REG_R0, RAM + 0x100)
    execute(uc, 0x5000 + 0x3D18, 0x5000 + 0xBECC)
    check(word(uc, RAM + 0xB68C) == RAM + 0x100, "stock strip handle")
    check(word(uc, 0x40014004 + 14 * 8) == 5, "stock strip SIO")
    check(word(uc, SIO + 36) == word(uc, SIO + 20) == 1 << 14, "stock strip high")
    for off in (True, False):
        for offset in (20, 24, 36):
            uc.mem_write(SIO + offset, bytes(4))
        uc.mem_write(RAM + 0x2824 + 0x161, bytes([off]))
        execute(uc, 0x5000 + 0xE000, 0x5000 + 0x4F30)
        execute(uc, 0x5000 + 0xE01C, 0x5000 + (0xE03A if off else 0xE052))
        check(word(uc, SIO + 36) == 1 << 14, "stock strip output")
        check(word(uc, SIO + (24 if off else 20)) == 1 << 14, "stock strip gate")
        check(word(uc, SIO + (20 if off else 24)) == 0, "unexpected strip toggle")
    print("Stock GPIO 14 high on startup and frame, low with strip disabled")


def stock_open_pipe(package, pipe):
    base = FLASH + 0x5000
    uc = cpu()
    uc.mem_write(base, package)
    uc.mem_write(RAM, package[0x34088:0x35648])
    uc.mem_protect(RAM + 0x1000, 0x1000, UC_PROT_READ | UC_PROT_WRITE | UC_PROT_EXEC)
    stage = 0x20001FE8
    config = 0x20002664
    sector = 0x101FF000
    uc.mem_map(sector, 4096, UC_PROT_READ)
    writes = []
    handle = 0x2000B4E0 + (pipe - 1) * 24
    msg = RAM + 0x32000
    queue, out, settings = msg + 0x100, msg + 0x200, msg + 0x400

    def put(addr, value):
        uc.mem_write(addr, struct.pack("<I", value))

    def stub(uc, addr, size, _):
        offset = addr - base
        if offset == 0x16C4:
            uc.reg_write(UC_ARM_REG_R0, queue)
        elif offset == 0x1D28:
            check(uc.reg_read(UC_ARM_REG_R0) == 4, "stock address allocation")
            uc.reg_write(UC_ARM_REG_R0, settings)
        elif offset == 0x3638:
            uc.reg_write(UC_ARM_REG_R0, 0)
        elif offset in (0x5904, 0x5984):
            src, n = uc.reg_read(UC_ARM_REG_R1), uc.reg_read(UC_ARM_REG_R2)
            if offset == 0x5904:
                check((src, n) == (sector, 1), "stock address erase extent")
                uc.mem_write(sector, bytes([255]) * 4096)
            else:
                check((src, n) == (settings, 4), "stock address write length")
                uc.mem_write(sector, bytes(uc.mem_read(src, n)))
            writes.append(offset)
            uc.mem_write(0x200027DC + 8, bytes(1))
            uc.reg_write(UC_ARM_REG_R0, 0)
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    for offset in (
        0x1D28,
        0x5864,
        0x3638,
        0x5904,
        0x5984,
        0xFF78,
        0x14184,
        0x16C4,
        0x16DC,
        0x3678,
    ):
        uc.hook_add(UC_HOOK_CODE, stub, begin=base + offset, end=base + offset)
    uc.hook_add(UC_HOOK_CODE, copy_memory, begin=base + 0xA970, end=base + 0xA970)
    put(handle, base + 0x219C0 + (pipe - 1) * 12)
    put(stage + 0x24, base + 0x15179)
    uc.mem_write(0x2000B6F4, bytes([pipe - 1]))

    def load_address(expected):
        put(settings, 0)
        put(0x20002E4C, 0)
        uc.mem_write(config, bytes(16))
        uc.reg_write(UC_ARM_REG_SP, RAM + 0x40000)
        execute(uc, 0x5000 + 0x154E4, 0x5000 + 0x15504, 500)
        uc.reg_write(UC_ARM_REG_SP, RAM + 0x40000)
        check(word(uc, config + 8) == sector, "stock address sector")
        check(word(uc, settings) == expected, "stock address shadow")
        check(word(uc, 0x20002E4C) == expected, "stock boot address")

    uc.mem_write(sector, b"\xff" * 4096)
    for count in range(5):
        partial = struct.pack("<I", 0x12345678)[:count] + b"\xff" * (4 - count)
        uc.mem_write(sector, partial)
        load_address(int.from_bytes(partial, "little"))
    uc.mem_write(sector + 4, b"\xa5" * 4092)
    put(sector, 0xAABBCCDD)
    load_address(0xAABBCCDD)
    for address, changed in [(0, False), (0x12345678, True), (0x12345678, False)]:
        previous = word(uc, sector)
        writes.clear()
        put(msg + 4, address)
        put(stage, 0)
        put(stage + 0x30, 0)
        uc.reg_write(UC_ARM_REG_R1, msg)
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        execute(uc, 0x5000 + 0x14C44, 0, 500)
        if changed:
            check(uc.mem_read(sector + 4, 4092) == b"\xff" * 4092, "stock erase tail")
        check(word(uc, sector) == (address or previous), "stock address in flash model")
        check(writes == ([0x5904, 0x5984] if changed else []), "stock address writes")
        check(word(uc, stage) == (0xB01 if address else 0), "stock address queue")
        check(word(uc, stage + 0x30) == address, "stock address argument")
    load_address(0x12345678)

    def ack(command, status=0):
        uc.mem_write(msg + 2, struct.pack("<H", command))
        uc.mem_write(msg + 12, struct.pack("<H", status))
        uc.reg_write(UC_ARM_REG_R0, stage)
        uc.reg_write(UC_ARM_REG_R1, 1)
        uc.reg_write(UC_ARM_REG_R2, msg)
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        execute(uc, 0x5000 + 0x1310C, 0, 2000)

    put(stage + 0x30, 0)
    put(msg + 4, 0)
    put(stage, 0x302)
    ack(0x8005)
    for step, expected in [
        (7, "4453130009000205f6"),
        (9, "445317020900082133"),
        (11, "445319020c00785634120b21"),
        (13, "445311000800eb73"),
        (15, "44531500090001e30b" if pipe == 1 else "44531500090002803b"),
    ]:
        check(uc.mem_read(stage, 2) == bytes([1, step]), "stock pipe setup step")
        uc.mem_write(queue, ring(out, 0))
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        execute(uc, 0x5000 + 0x13A94, 0, 4000)
        length = int.from_bytes(uc.mem_read(queue + 14, 2), "little")
        check(uc.mem_read(out, length).hex() == expected, "stock pipe setup frame")
        ack(0x8002, 2)
        check(uc.mem_read(stage, 2) == bytes([2, step]), "stock setup still pending")
        ack(0x8002)
    check(uc.mem_read(stage, 2) == bytes(2), "stock pipe setup finished")
    check(uc.mem_read(handle + 4, 2) == bytes([1, 0]), "stock pipe opened")
    ack(0x4012, pipe)
    stock_cable_return(uc, pipe, queue, out, ack, msg)
    writes.clear()
    put(msg + 4, 0xAABBCCDD)
    uc.reg_write(UC_ARM_REG_R1, msg)
    uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
    execute(uc, 0x5000 + 0x14C44, 0, 500)
    uc.mem_write(queue, ring(out, 0))
    uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
    execute(uc, 0x5000 + 0x13A94, 0, 4000)
    check(writes == [0x5904, 0x5984], "pairing change on an active pipe")
    check(uc.mem_read(stage, 2) == bytes([2, 11]), "pending address change")
    check(uc.mem_read(out, 12).hex() == "445319020c00ddccbbaab5e5", "new address frame")
    ack(0x8002, 0x10B)
    check(uc.mem_read(stage, 2) == bytes(2), "address rejection still pending")
    check(word(uc, sector) == 0xAABBCCDD, "rejected address in simulated flash")
    check(uc.mem_read(stage + 0x16, 1) == b"\x01", "enabled flag after rejection")
    tx = msg + 0x2000
    put(handle + 16, tx)
    uc.mem_write(tx, ring(tx + 32, 0))
    uc.mem_write(queue, ring(out, 0))
    for _ in range(8):
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        execute(uc, 0x5000 + 0x13A94, 0, 4000)
        check(uc.mem_read(stage, 2) == bytes(2), "unexpected address retry")
        check(uc.mem_read(queue + 14, 2) == bytes(2), "unexpected radio traffic")


def stock_cable_return(uc, pipe, queue, out, ack, reply):
    base = FLASH + 0x5000
    stage = RAM + 0x1FE8
    link, role = RAM + 0xB6EE, RAM + 0x15BE
    cable, relay, reconfigure = RAM + 0xB6EF, RAM + 0xB6F0, RAM + 0xB6F1
    incoming, msg = RAM + 0x33000, RAM + 0x34000

    spi = RAM + 0x35000
    radio = RAM + 0x36000
    check(word(uc, base + 0x1641C) == word(uc, base + 0x1618C) == RAM + 0x2E5C, "cable handle")
    check(word(uc, base + 0x15824) == word(uc, base + 0x15440) == word(uc, base + 0x1537C) == RAM + 0x2E50, "radio handle")
    uc.mem_write(RAM + 0x2E5C, struct.pack("<I", spi))
    uc.mem_write(RAM + 0x2E50, struct.pack("<I", radio))
    callback = word(uc, base + 0x16420)
    check(callback == base + 0x1610D, "stock cable callback address")

    def stub(uc, addr, size, _):
        offset = addr - base
        if offset == 0x12DBC and uc.reg_read(UC_ARM_REG_R0) == spi:
            return
        if offset == 0x32EC:
            check(uc.reg_read(UC_ARM_REG_R2) == 2, "cable header length")
            uc.mem_write(uc.reg_read(UC_ARM_REG_R1), bytes([2, status]))
        elif offset in (0x31B8, 0x31FC):
            uc.reg_write(UC_ARM_REG_R0, 0)
        elif offset == 0x3794:
            uc.reg_write(UC_ARM_REG_R0, int(expired))
        elif offset == 0x16D0:
            check(uc.reg_read(UC_ARM_REG_R2) == 32, "dock packet length")
            uc.reg_write(UC_ARM_REG_R0, 1)
        elif offset == 0x16AC:
            uc.reg_write(UC_ARM_REG_R0, incoming)
        elif offset == 0xA964:
            uc.mem_write(uc.reg_read(UC_ARM_REG_R0), bytes(uc.reg_read(UC_ARM_REG_R2)))
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    for offset in (
        0x16AC,
        0x16D0,
        0xA964,
        0x33D4,
        0xD644,
        0x12DBC,
        0xFF50,
        0x31B8,
        0x31FC,
        0x32EC,
        0x3794,
    ):
        uc.hook_add(UC_HOOK_CODE, stub, begin=base + offset, end=base + offset)

    def call(offset, arg=0):
        uc.reg_write(UC_ARM_REG_R0, arg)
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        execute(uc, 0x5000 + offset, 0, 4000)

    def byte(addr):
        return uc.mem_read(addr, 1)[0]

    check(byte(stage + 0x16) == 1 and byte(link) == 1, "active radio")
    uc.mem_write(RAM + 0x1E60, bytes(8))
    for i in range(4):
        buf = spi + 0x200 * (i + 1)
        uc.mem_write(spi + 0x10 + i * 4, struct.pack("<I", buf))
        uc.mem_write(buf, ring(buf + 32, 0))
    uc.mem_write(spi + 0x30, struct.pack("<II", 100, 1000))
    uc.mem_write(spi + 0x48, struct.pack("<I", callback))
    uc.mem_write(spi, bytes([13, 0]))
    uc.mem_write(cable, bytes(1))
    expired = False
    status = 0x82
    call(0x12DBC, spi)
    check(not byte(cable) and byte(spi) == 13, "early stock cable retry")
    for state in (2, 13):
        for status in range(256):
            uc.mem_write(spi, bytes([state, 0]))
            uc.mem_write(cable, bytes(1))
            expired = state == 13
            call(0x12DBC, spi)
            attached = 0 < status < 255
            check(
                byte(cable) == byte(spi + 1) == attached,
                f"stock cable {state} {status}",
            )
            check(byte(spi) == (1 if attached else state), "stock cable state")
    uc.mem_write(cable, bytes(1))
    uc.mem_write(spi, bytes([2, 0]))
    snapshot = bytes(uc.mem_read(RAM, 0x40000))

    def handshake(selected, delay):
        before = bytes(uc.mem_read(RAM, 0x40000))
        cable_tx, radio_tx = [], []

        def capture(uc, addr, size, _):
            if addr != base + 0x579C:
                prefix = addr == base + 0x56FC
                data = uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 6 if prefix else 4)
                (radio_tx if prefix else cable_tx).append(bytes(data))
                if not prefix:
                    return
            uc.reg_write(UC_ARM_REG_R0, int(addr == base + 0x579C))
            uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

        hooks = [
            uc.hook_add(UC_HOOK_CODE, capture, begin=base + a, end=base + a)
            for a in (0x15DE6, 0x15E1A, 0x1624A, 0x56FC, 0x579C)
        ]
        try:
            local, remote = 8 + pipe, 8 + selected
            check(not byte(RAM + 0xB6F2) and not byte(RAM + 0xB6EB), "premature dock")

            def tick():
                execute(uc, 0x5000 + 0x1073E, 0x5000 + 0x10746, 8000)
                check(byte(cable) and byte(link) and not byte(reconfigure), "lost dock")

            for cmd in (1, 2):
                tick()
                check(cable_tx.pop() == slot(cmd, local)[2:6], "local request")
                uc.mem_write(incoming, ring(incoming + 32, 32))
                uc.mem_write(incoming + 32, slot(cmd, local)[2:])
                tick()
                check(byte(RAM + 0xB6F2) == (cmd == 2), "local connection")
            for _ in range(delay):
                tick()
            ack(0x4011, selected)
            uc.mem_write(queue, ring(out, 0))
            tick()
            tick()
            check(uc.mem_read(stage, 2) == bytes([2, 17]), "dock handshake read")
            check(radio_tx == [b"DP" + slot(1, 6)[2:6]], "host probe")
            source = RAM + 0x39000
            data = b"DP" + slot(2, 2 + selected)[2:6]
            uc.mem_write(source, ring(source + 32, len(data)))
            uc.mem_write(source + 32, data)
            uc.mem_write(reply + 16, struct.pack("<IHH", source, 0, len(data)))
            ack(0x801F if selected == 1 else 0x8211, selected)
            tick()
            check(byte(RAM + 0xB6EB) == 1, "remote connection")
            check(cable_tx == [slot(2, remote)[2:6]], "remote notification")
            tick()
            check(radio_tx[1:] == [b"DP" + slot(2, 6)[2:6]], "host confirmation")
            check(uc.mem_read(RAM + 0x15C0, 4) == bytes([1, 4, 1, 4]), "dock phases")
            for _ in range(8):
                tick()
            check(not byte(stage), "unexpected restart")
        finally:
            for hook in hooks:
                uc.hook_del(hook)
            uc.mem_write(RAM, before)

    def forward_lighting(selected):
        captured = []

        def push(uc, addr, size, _):
            captured.append(bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 34)))
            uc.reg_write(UC_ARM_REG_R0, 0)
            uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

        hook = uc.hook_add(UC_HOOK_CODE, push, begin=base + 0x56FC, end=base + 0x56FC)
        before = bytes(uc.mem_read(RAM, 0x40000))
        payload = bytes(range(24))
        try:
            for enabled in (False, True):
                for target in (8, 8 + pipe, 8 + selected):
                    uc.mem_write(RAM, before)
                    uc.mem_write(RAM + 0xB6EB, bytes([enabled]))
                    uc.mem_write(incoming, ring(incoming + 32, 32))
                    uc.mem_write(incoming + 32, slot(21, target, payload)[2:])
                    captured.clear()
                    call(0x15F44)
                    expected = [b"DP" + slot(21, 6, payload)[2:]] if enabled and target != 8 + pipe else []
                    check(captured == expected, f"stock relay lighting {pipe} {target} {captured}")
        finally:
            uc.hook_del(hook)
            uc.mem_write(RAM, before)

    def forward_read(selected, docked):
        handle = word(uc, stage + 0x18)
        source = RAM + 0x39000
        for offset in (8, 12):
            uc.mem_write(word(uc, handle + offset), ring(source + offset * 128, 0))
        if docked:
            forward_lighting(selected)
        waiting = bytes(uc.mem_read(RAM, 0x40000))
        for enabled, valid, key in (
            (True, True, 4),
            (True, True, 0),
            (False, True, 4),
            (True, False, 4),
        ):
            uc.mem_write(RAM, waiting)
            uc.mem_write(RAM + 0xB6F2, bytes([enabled]))
            rows = bytes([0, key, 0, 0, 0])
            data = bytearray(b"DP" + slot(10, 2 + selected, rows)[2:11])
            if not valid:
                data[5] ^= 1
            uc.mem_write(source, ring(source + 32, len(data)))
            uc.mem_write(source + 32, bytes(data))
            uc.mem_write(reply + 16, struct.pack("<IHH", source, 0, len(data)))
            ack(0x801F if selected == 1 else 0x8211, selected)
            check(not byte(stage) and byte(word(uc, handle + 12) + 14) == len(data), "stock read reply")
            sent = []

            def capture(uc, addr, size, _):
                sent.append(bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 32)))

            hook = uc.hook_add(UC_HOOK_CODE, capture, begin=base + 0x1624A, end=base + 0x1624A)
            try:
                call(0x14FA0)
            finally:
                uc.hook_del(hook)
            expected = [slot(10, 8 + selected, rows)[2:]] if docked and enabled and valid else []
            check(sent == expected, f"stock relay output {sent} {expected}")

    def after_dock_reset(docked):
        nonlocal expired
        for index in range(7):
            handle = RAM + 0xB4E0 + index * 24
            if index < 2:
                uc.mem_write(handle, struct.pack("<I", base + 0x219C0 + index * 12))
            for j in range(3):
                buf = RAM + 0x37000 + (3 * index + j) * 32
                uc.mem_write(handle + 8 + j * 4, struct.pack("<I", buf))
        for i in range(4):
            buf = radio + 0x200 * (i + 1)
            uc.mem_write(radio + 0x10 + i * 4, struct.pack("<I", buf))
            uc.mem_write(buf, ring(buf + 32, 0))
        uc.mem_write(radio, bytes([1, 1]))
        check(byte(spi + 1) and byte(cable), "missing cable before reset")
        call(0x13A94)
        check(byte(stage) == 3, "early dock restart")
        expired = True
        call(0x13A94)
        expired = False
        check(byte(radio) == 2 and not byte(radio + 1), "radio SPI reset")
        check(byte(spi + 1) and byte(cable) and byte(relay) == docked, "cable changed during radio reset")
        check(not byte(reconfigure), "unexpected second radio reset")
        selected = 3 - pipe if docked else pipe
        for step, frame, reply in (
            (1, "4453010008004c68", 0x8001),
            (2, "44530400080009d4", 0x8004),
            (3, "445305000800bda2", 0x8005),
            (7, "4453130009000166c6" if docked else "4453130009000205f6", 0x8002),
            (9, "445317020900082133", 0x8002),
            (11, "445319020c00785634120b21", 0x8002),
            (13, "445311000800eb73", 0x8002),
            (15, "44531500090001e30b" if selected == 1 else "44531500090002803b", 0x8002),
        ):
            check(uc.mem_read(stage, 2) == bytes([1, step]), "dock startup step")
            uc.mem_write(queue, ring(out, 0))
            call(0x13A94)
            check(uc.mem_read(out, byte(queue + 14)).hex() == frame, "dock frame")
            if reply == 0x8002:
                ack(reply, 2)
                check(uc.mem_read(stage, 2) == bytes([2, step]), "dock pending")
            ack(reply, int(reply == 0x8001))
        check(not byte(stage) and byte(role) == 1 + docked, "dock setup completion")
        check(byte(RAM + 0xB4E4 + (selected - 1) * 24) == 1, "dock open pipe")
        check(not byte(link) and not byte(reconfigure), "dock premature link")
        ack(0x4012, selected)
        check(byte(link), "dock link event")
        uc.mem_write(RAM + 0x2E60, struct.pack("<I", RAM + 0x39800))
        uc.mem_write(RAM + 0x39800, bytes([pipe, 8 + pipe if docked else pipe]))
        if docked:
            handle = RAM + 0xB4E0 + (selected - 1) * 24
            for offset in (8, 12):
                uc.mem_write(word(uc, handle + offset), ring(RAM + 0x39000 + offset * 128, 0))
            for delay in (0, 1, 8):
                handshake(selected, delay)
        ack(0x4011, selected)
        uc.mem_write(queue, ring(out, 0))
        call(0x13A94)
        check(word(uc, stage + 0x18) == RAM + 0xB4E0 + (selected - 1) * 24, "dock read pipe")
        call(0x13A94)
        expected = "44531f000800b1d1" if selected == 1 else "4453110208008b1d"
        check(uc.mem_read(out, byte(queue + 14)).hex() == expected, "dock read command")
        forward_read(selected, docked)

    for docked in (False, True):
        for sender in (5, 7, 8, 9, 10):
            uc.mem_write(RAM, snapshot)
            uc.mem_write(relay, bytes([docked]))
            uc.mem_write(role, bytes([1 + docked]))
            uc.mem_write(incoming, ring(incoming + 32, 32))
            uc.mem_write(incoming + 32, slot(1, sender)[2:])
            uc.mem_write(queue, ring(out, 0))
            uc.mem_write(cable, bytes(1))
            expired = False
            status = 0x82
            call(0x12DBC, spi)
            call(0x15C80, msg)
            restart = docked != (sender >= 8)
            routed = sender == 8 or (docked and sender in (9, 10))
            check(byte(cable) == 1, "dock probe detached")
            check(byte(msg) == (4 if restart else 1), "dock probe delivery")
            check(byte(role) == 1 + routed and byte(relay) == routed, "dock role")
            check(byte(reconfigure) == restart, "dock reconfiguration")
            call(0x16128)
            check(not byte(reconfigure), "dock reconfiguration still pending")
            if restart:
                check(uc.mem_read(stage, 2) == bytes([1, 4]), "dock restart")
                check(not byte(link), "dock retained old radio")
                call(0x13A94)
                check(
                    uc.mem_read(out, byte(queue + 14)).hex() == "4453030008002485",
                    "dock restart frame",
                )
                if sender in (5, 8):
                    after_dock_reset(sender == 8)
            else:
                check(not byte(stage) and byte(link), "unexpected dock restart")

    for sender, enabled, connected in (
        (5, True, True),
        (5, True, False),
        (7, True, True),
        (7, True, False),
        (5, False, False),
        (8, True, True),
    ):
        uc.mem_write(RAM, snapshot)
        uc.mem_write(stage + 0x16, bytes([enabled]))
        uc.mem_write(link, bytes([connected]))
        switched = sender == 8
        uc.mem_write(relay, bytes([switched]))
        uc.mem_write(role, bytes([1 + switched]))
        uc.mem_write(incoming, ring(incoming + 32, 32))
        uc.mem_write(incoming + 32, slot(1, sender)[2:])
        uc.mem_write(queue, ring(out, 0))
        uc.mem_write(cable, bytes(1))
        expired = False
        status = 0x82
        call(0x12DBC, spi)
        check(byte(cable) == 1, "stock cable attached")
        call(0x15C80, msg)
        check(byte(msg) == 1 and not byte(reconfigure), "stock cable sender")
        check(byte(role) == 1 + switched and byte(relay) == switched, "cable role")
        uc.mem_write(spi + 0x2C, bytes([1]))
        call(0x12DBC, spi)
        check(byte(spi) == 9, "stock cable poll")
        status = 0xFF
        call(0x12DBC, spi)
        check(byte(spi) == 9 and byte(cable), "premature cable loss")
        expired = True
        call(0x12DBC, spi)
        check(byte(spi) == 13, "stock cable retry")
        restart = switched or not enabled
        check(byte(cable) == 0 and byte(role) == 1, "stock cable detached")
        check(byte(reconfigure) == restart, "radio reconfiguration flag")
        call(0x16128)
        check(not byte(reconfigure), "reconfiguration still pending")
        if restart:
            check(uc.mem_read(stage, 2) == bytes([1, 4]), "stock restart request")
            check(not byte(link), "link retained on reconfiguration")
            call(0x13A94)
            check(
                uc.mem_read(out, byte(queue + 14)).hex() == "4453030008002485",
                "reconfiguration frame",
            )
        else:
            check(not byte(stage) and byte(link) == connected, "radio not retained")
            handle = RAM + 0xB4E0 + (pipe - 1) * 24
            check(byte(handle + 4) == 1 and byte(stage + 0x16) == 1, "radio disabled")
    uc.mem_write(RAM, snapshot)


def stock_frames(package):
    base = FLASH + 0x5000
    stock_radio_spi(package)
    for pipe in (1, 2):
        stock_open_pipe(package, pipe)
        stock_pipe_events(package, pipe)
    print("Six combined stock cable and radio handshakes stayed connected")
    print("Stock radio reply routing matched 16 input and 12 lighting cases")
    print("Four stock role changes reset only the radio SPI link")
    print("Stock SPI cable detection matched all 1,024 status cases")
    print(
        "Stock cable return retained enabled RF in eight cases and requested reconfiguration in four"
    )
    print(
        "Both stock hands kept the rejected address in simulated flash without an immediate retry"
    )
    for offset, pipe, expected in [
        (0x2340, 0, "4453010008004c68"),
        (0x2450, 0, "44530400080009d4"),
        (0x24D8, 0, "445305000800bda2"),
        (0x2C0C, 0, "445325000800f395"),
        (0x2E2C, 0, "445322000800dec4"),
        (0x2C94, 0, "445321000800025f"),
        (0x27F8, 1, "44531700130044500a0305ce010000000079aa"),
        (0x27F8, 2, "44531800130044500a0405b70100000000cd3f"),
        (0x2958, 1, "44531f000800b1d1"),
        (0x2958, 2, "4453110208008b1d"),
    ]:
        uc = cpu()
        uc.mem_write(base, package)
        uc.mem_write(RAM, ring(RAM + 256, 0))
        if pipe:
            payload = b"DP" + slot(10, pipe + 2, bytes([1, 0, 0, 0, 0]))[2:11]
            uc.mem_write(RAM + 32, ring(RAM + 512, len(payload)))
            uc.mem_write(RAM + 512, payload)
            uc.mem_write(RAM + 64, struct.pack("<IIH", pipe, RAM + 32, 0))
            uc.reg_write(UC_ARM_REG_R1, RAM + 64)
        uc.reg_write(UC_ARM_REG_R0, RAM)
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        uc.hook_add(UC_HOOK_CODE, copy_memory, begin=base + 0xA970, end=base + 0xA970)
        uc.emu_start(base + offset + 1, FLASH, count=3000)
        check(
            uc.reg_read(UC_ARM_REG_PC) == FLASH and uc.reg_read(UC_ARM_REG_R0) == 0,
            "frame builder",
        )
        n = struct.unpack("<H", uc.mem_read(RAM + 14, 2))[0]
        check(uc.mem_read(RAM + 256, n).hex() == expected, "stock coprocessor frame")
    print(
        "Stock ARM address handling, startup, link events and frames matched on both radio pipes"
    )


class Replay:
    wait_sites = 1

    def __init__(self, mask, fault, right, keys_only=False):
        self.keys_only = keys_only
        self.fault = fault
        self.right = right
        self.reg = {
            RESET: mask,
            WD: 0,
            WD + 0x0C: 0,
            WD + 0x10: 0,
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
        self.outputs = 0
        self.selected = None
        self.tx = bytearray()
        self.reply = b"\x02\x82"
        self.pending = []
        self.rows = []
        self.pages = []
        self.strips = []
        self.strip_start = None
        self.loads = []
        self.press = 15000
        self.switches = None
        self.limit = None
        self.paused_alarm = None
        self.slept = self.wakes = self.scans = self.longest = 0
        self.dma_end = None
        self.dma_wakes = 0
        self.sleep_case = False
        self.edges = []
        self.idle_headers = 0
        self.ready_at = None
        self.ready_enabled = False
        self.stop_at_feed = 2
        self.max_alarm = 8000

    def expire(self, loader, fault):
        return self.watchdog_restart(loader, Replay(MASK, fault, self.right))

    def watchdog_restart(self, loader, restart):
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
        check(restart.right == self.right, "watchdog changed hand")
        restart.reg[WD + 8] = 1
        restart.reg[WD + 0x1C] = marker
        return restart

    def finish(self):
        data = bytes(self.tx)
        if self.ticks >= 20000 and self.selected == 21 and len(data) == 2:
            self.idle_headers += 1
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
                self.edges.append(self.ticks)
                if len(self.rows) == 1:
                    self.pending.extend(
                        [
                            slot(52, 5, bytes([1, 0, 0, 0])),
                            slot(20, 5, bytes([255] * 4)),
                            slot(23, 5, bytes([0, 1, 2, 3, 4])),
                            slot(21, 5, bytes.fromhex("f5924724000000000000")),
                        ]
                    )
                    if self.sleep_case:
                        self.pending.append(slot(4, 5))
                elif self.sleep_case and len(self.rows) == 2:
                    self.pending.append(slot(20, 5, bytes([255] * 4)))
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
            if self.switches is not None:
                columns = 255
                for start, end, row, column in self.switches:
                    if start <= self.ticks < end and not self.pins & (256 << row):
                        columns &= ~(1 << column)
                return (self.right << 25) | columns
            pressed = (
                self.press is not None
                and self.press <= self.ticks < self.press + 15000
                and not (self.pins & 256)
            )
            return (self.right << 25) | (255 - pressed)
        if addr in (DMA + 12, DMA + 76) and self.dma_end is not None:
            if self.ticks < self.dma_end:
                return 1 << 24
            self.dma_end = None
        if addr == SPI + 12:
            return 2 | (4 if self.received < len(self.tx) else 0)
        if addr == SPI + 8:
            i = self.received
            self.received += 1
            return self.reply[i] if self.selected == 21 and i < len(self.reply) else 255
        if addr == PIO + 4:
            return 1 << 24
        return self.reg[addr]

    def advance(self, end):
        self.limit = end
        self.uc.emu_start(self.pc, self.halt - 1, count=200000)
        self.pc = self.uc.reg_read(UC_ARM_REG_PC) | 1
        check(
            self.ticks == end, f"stalled at {self.pc:#x} tick {self.ticks} wanted {end}"
        )

    def wait(self, uc, address, size, _):
        check(uc.reg_read(UC_ARM_REG_PRIMASK) == 1, "wait interrupts unmasked")
        check(word(uc, 0xE000E100) == 0x2801, "wake sources")
        check(
            self.selected in (None, 19) and self.reg[0x40054038] == 1,
            "idle bus and timer",
        )
        delay = (self.reg[0x40054010] + 18000 - self.ticks) & 0xFFFFFFFF
        at_boundary = self.paused_alarm == (address, self.ticks)
        self.paused_alarm = None
        check(
            (delay > 0 or at_boundary) and delay <= self.max_alarm,
            f"missed alarm {delay}",
        )
        wake = self.ticks + delay
        if self.reg[0x40014100]:
            check(self.reg[0x40014100] == 0x11111111, "column level IRQs")
            check(not self.pins & 0x1F00, "rows not armed")
            if self.switches is not None:
                for start, end, _, _ in self.switches:
                    if self.ticks < end:
                        wake = min(wake, max(start, self.ticks))
            elif self.press and self.ticks < self.press <= wake:
                wake = self.press
        if self.selected == 19:
            check(
                self.dma_end is not None and self.reg[DMA + 0x404] == 2, "PWM interrupt"
            )
            wake = min(wake, self.dma_end)
        if self.ready_at is not None and self.ready_enabled and self.ready_at <= wake:
            wake = max(self.ticks, self.ready_at)
        if self.limit and self.limit <= wake:
            if self.limit == self.ticks + delay:
                self.paused_alarm = (address, self.limit)
            self.slept += self.limit - self.ticks
            self.ticks = self.limit
            uc.emu_stop()
            return
        if wake == self.dma_end:
            self.dma_wakes += 1
        self.wakes += int(wake == self.press)
        self.longest = max(self.longest, wake - self.ticks)
        self.slept += wake - self.ticks
        self.ticks = wake
        uc.reg_write(UC_ARM_REG_PC, (address + size) | 1)

    def write(self, uc, offset, size, value, base):
        addr = base + offset
        check(
            size == 4 and uc.reg_read(UC_ARM_REG_PRIMASK) == 1,
            "unmasked register write",
        )
        if not self.strip_limit:
            if addr in (SIO + 20, SIO + 24, SIO + 36):
                check(not value & (3 << 13), "strip pins driven")
            check(base != PIO, "strip PIO enabled")
        if addr == SIO + 20 and value & (1 << 14):
            check(
                self.outputs & (1 << 14) and not self.pins & (1 << 14),
                "strip power order",
            )
            check(
                self.reg[0x40014004 + 8 * 13] == 6 and self.reg[PIO] == 1,
                "strip powered before PIO setup",
            )
            self.strip_start = self.ticks
        if self.keys_only:
            if addr == SIO + 20:
                check(not value & (1 << 15), "LED driver enabled")
            if addr == SIO + 24:
                check(not value & (1 << 19), "LED driver selected")
            check(base not in (DMA, PIO), "unexpected lighting peripheral write")
        self.writes += 1
        if addr == SIO + 36:
            self.outputs |= value
        elif addr == SIO + 40:
            self.outputs &= ~value
        if addr == 0x40014004 + 8 * 22 and value == 1:
            for pin in (18, 19, 21):
                check(
                    self.reg.get(0x40014004 + 8 * pin, 0x1F) == 5
                    and self.pins & self.outputs & (1 << pin),
                    f"GPIO {pin} not driven high before SPI clock",
                )
        if addr == SIO + 24:
            check(not value & (1 << 18), "radio selected in wired build")
            if value in (1 << 19, 1 << 21):
                mode = 0xB87 if value == 1 << 21 else 0xB07
                check(self.reg.get(SPI) == mode, "wrong LED or Neuron SPI mode")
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
            if len(self.loads) == self.stop_at_feed:
                uc.emu_stop()
        elif addr == SIO + 24:
            self.scans += int(value == 256)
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
            count = self.reg[channel + 8]
            self.reg[channel + 8] = 0
            if channel == DMA:
                check(self.reg[DMA + 76] & (1 << 21) == 0, "quiet PWM RX")
                self.dma_end = self.ticks + 800
                self.tx.extend(uc.mem_read(self.reg[channel], 200))
            elif channel == DMA + 128:
                check(
                    self.strip_start is not None
                    and self.ticks - self.strip_start >= 1000,
                    "strip power delay",
                )
                check(
                    count == 53 and self.reg[channel + 4] == PIO + 16,
                    "strip DMA target",
                )
                frame = bytes(uc.mem_read(self.reg[channel], 4 * count))
                check(max(frame) <= self.strip_limit // 2, "strip brightness exceeded")
                self.strips.append(frame)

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
        self.strip_limit = 0 if self.keys_only else strip
        current = 0 if self.keys_only else key_current(strip)
        self.package = build(elf, metadata, current, strip)
        validate(uc, self.package)
        wait = bytes.fromhex("bff34f8f30bf")
        check(self.package.count(wait) == self.wait_sites, "unexpected DSB WFI count")
        offset = 0
        for _ in range(self.wait_sites):
            offset = self.package.index(wait, offset) + 4
            wfi = FLASH + 0x5000 + offset
            uc.hook_add(UC_HOOK_CODE, self.wait, begin=wfi, end=wfi)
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
            (uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1))
            == (current, strip),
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
        check(bool(self.dma_wakes) != self.keys_only, "unexpected PWM wake state")
        if self.switches is not None:
            expected = [
                bytes([a, b, 0, 0, 0])
                for a, b in [(0, 0), (1, 0), (1, 1), (0, 1), (0, 0)]
            ]
            check(self.rows == expected, f"bounce or shared column {self.rows}")
            for transition, sent in zip([17500, 23500, 31000, 41000], self.edges[1:]):
                minimum = 4000 if transition == 17500 else 3000
                check(
                    minimum <= sent - transition < minimum + 3000,
                    f"shared column delay {self.edges}",
                )
            check(self.scans < 40, "did not rearm after release")
        elif self.press is None:
            check(self.rows == [bytes(5)], "idle retransmitted matrix")
            check(self.scans == 1 and self.wakes == 0, "idle matrix rescanned")
        else:
            check(
                self.rows == [bytes(5), bytes([1, 0, 0, 0, 0]), bytes(5)],
                f"unexpected rows {self.rows}",
            )
            check(
                self.wakes == 1 and self.scans < 32 and self.slept > 60000,
                "matrix idle",
            )
            check(
                3000 <= self.edges[1] - self.press < 6000, f"press delay {self.edges}"
            )
            check(
                3000 <= self.edges[2] - self.press - 15000 < 6000,
                f"release delay {self.edges}",
            )
        if self.sleep_case or (self.keys_only and self.press is None):
            check(self.longest > 6000, f"missing extended sleep {self.longest}")
            check(self.longest <= 8000, "missed idle service")
        else:
            check(self.longest <= 1000, "missed wired service")
        if self.keys_only:
            check(not self.pages and not self.strips, "lighting traffic")
        else:
            check(self.pages[-1][:6] == bytes([80, 1, 0, 1, 2, 3]), "key LED payload")
            check(bool(self.strips) == bool(strip), "strip selection")
            current = key_current(strip)
            startup = [
                b"\x52\x00\x28",
                b"\x52\x02\xb3",
                bytes([0x52, 1, current]),
                b"\x51\x01" + bytes([255]) * 198,
                b"\x50\x01" + bytes(198),
                b"\x52\x00\x29",
            ]
            check(self.pages[:6] == startup, "key LED cold start")
            check(
                all(p[:2] == b"\x50\x01" and len(p) == 200 for p in self.pages[6:]),
                "unexpected register writes after startup",
            )
        if inject:
            self.exceptions(uc, halt, panic)
        stack = uc.mem_read(0x2003C000, 16384)
        used = len(stack.lstrip(b"\xa5"))
        check(used < 16384, "stack overflow")
        print(
            f"right={self.right}, watchdog loads {self.loads}, stack touched {used}, waited {self.slept}, column wakes {self.wakes}, scans {self.scans}"
        )


def stock_matrix(package, switches, duration=100):
    base = FLASH + 0x5000
    uc = cpu()
    uc.mem_write(base, package)
    uc.mem_map(TIMER & ~4095, 4096)
    uc.mem_map(SIO, 4096)
    edges = []
    reads = 0

    def service(uc, addr, size, _):
        nonlocal reads
        offset = addr - base
        if offset == 0x3B84:
            config = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 4))
            pin = RAM + 0x100 + 16 * config[0]
            uc.mem_write(pin, config)
            uc.mem_write(uc.reg_read(UC_ARM_REG_R0), struct.pack("<I", pin))
        elif offset == 0x3B8C:
            row = uc.mem_read(uc.reg_read(UC_ARM_REG_R0), 1)[0]
            pressed = sum(
                key for start, end, key in switches if row == 8 and start <= now < end
            )
            uc.mem_write(SIO + 4, struct.pack("<I", 255 - pressed))
            return
        elif offset == 0x3DB0:
            reads += 1
            return
        elif offset == 0xA964:
            uc.mem_write(uc.reg_read(UC_ARM_REG_R0), bytes(uc.reg_read(UC_ARM_REG_R2)))
        elif offset == 0x10814:
            check(uc.reg_read(UC_ARM_REG_R1) & 255 == 10, "stock matrix command")
            edges.append((now, uc.reg_read(UC_ARM_REG_R2) & 255))
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    for offset in (
        0x3B84,
        0x3B8C,
        0x3DB0,
        0x382C,
        0x3678,
        0x3BE4,
        0x3BEC,
        0xA964,
        0x10814,
    ):
        uc.hook_add(UC_HOOK_CODE, service, begin=base + offset, end=base + offset)
    uc.hook_add(UC_HOOK_CODE, copy_memory, begin=base + 0xA970, end=base + 0xA970)
    execute(uc, 0x5000 + 0xFCF8, 0x5000 + 0xFD5E, count=500)
    check(word(uc, 0x20002038) == 20000, "stock debounce ticks")
    uc.reg_write(UC_ARM_REG_SP, RAM + 0x40000)
    for now in range(duration):
        uc.mem_write(TIMER, struct.pack("<I", now * 1000))
        uc.reg_write(UC_ARM_REG_R0, 0x20001E70)
        uc.reg_write(UC_ARM_REG_LR, FLASH + 1)
        execute(uc, 0x5000 + 0xFDB4, 0, count=5000)
    check(reads == duration * 40, f"stock column reads {reads}")
    return edges


def compare_matrix(mask, loader, elf, package):
    for name, switches, stock, rust in [
        ("idle", [], [], []),
        ("ordinary", [(30, 70)], [30, 70], [30, 70]),
        ("short", [(30, 45)], [30, 51], [30, 45]),
        ("bounce", [(30, 31), (33, 70)], [30, 70], [33, 70]),
        ("pulse", [(30, 31)], [30, 51], []),
        ("double", [(30, 40), (50, 60)], [30, 60], [30, 40, 50, 60]),
    ]:
        edges = stock_matrix(package, [(start, end, 1) for start, end in switches])
        check(
            edges == [(t, 1 - i % 2) for i, t in enumerate(stock)],
            f"stock {name} {edges}",
        )
        board = Replay(mask, None, False)
        board.switches = [(start * 1000, end * 1000, 0, 0) for start, end in switches]
        board.limit = 100000
        uc, run, halt, _ = board.start(loader, elf, False, 0, False)
        uc.emu_start(run, halt - 1, count=30000000)
        check(board.ticks == board.limit, "comparison ended early")
        check(
            board.rows == [bytes([i % 2, 0, 0, 0, 0]) for i in range(len(rust) + 1)],
            f"Rust {name} {board.rows}",
        )
        for i, (sent, t) in enumerate(zip(board.edges[1:], rust)):
            minimum = 4000 if name == "bounce" and i == 0 else 3000
            check(
                minimum <= sent - t * 1000 < minimum + 3000,
                f"Rust {name} {board.edges}",
            )
        print(
            f"Matrix {name}: stock submit ms {stock}, wired Rust send us {board.edges[1:]}, Rust scans {board.scans}"
        )
    for gap in (1, 20):
        switches = []
        for start in range(200, 2200, 200):
            switches.extend(
                [(start, start + 40, 1), (start + 40 + gap, start + 80 + gap, 2)]
            )
        edges = stock_matrix(package, switches, 2400)
        expected = [
            edge for start, end, key in switches for edge in ((start, key), (end, 0))
        ]
        check(edges == expected, f"stock alternating keys {edges}")
        print(
            f"Matrix alternating keys, gap {gap} ms: {len(edges)} stock submissions for 20 taps"
        )


class PairedHalf(Replay):
    def __init__(self, loader, elf, right, active, peer, strip, keys_only):
        super().__init__(MASK, None, right, keys_only)
        self.active = right == active
        self.peer = peer
        self.press = 50000 if self.active else None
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


def paired(loader, elf, binary, strip, active, keys_only=False):
    with subprocess.Popen(
        [binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE
    ) as peer:
        boards = [
            PairedHalf(loader, elf, right, active, peer, strip, keys_only)
            for right in [False, True]
        ]
        for time in range(100, 95001, 100):
            for board in boards:
                board.advance(time)
            if time in [45000, 65000, 90000]:
                held = time == 65000
                colour = bytes([0, 204, 0, 0] if held else [204, 0, 0, 0])
                for board in boards:
                    check(
                        board.matrix == int(held) << (15 * active)
                        and board.layer == held,
                        "controller layer or keys",
                    )
                    if keys_only:
                        continue
                    check(
                        board.pwm[-1][1] == colour,
                        f"layer frame at {time}: {board.pwm}",
                    )
                    if strip:
                        expected = (strip // 2) << (24 if held else 16)
                        check(
                            board.strips[-1] == struct.pack("<I", expected) * 53,
                            "strip frame",
                        )
        peer.stdin.close()
        check(peer.wait(timeout=5) == 0, "controller failed")
        for board in boards:
            if keys_only:
                check(not board.pages and not board.strips, "paired lighting traffic")
                continue
            changes = [(t, c) for t, c in board.pwm if t >= 45000]
            check(len(changes) == 2, f"unexpected PWM updates {changes}")
            for (t, _), edge in zip(changes, [54000, 74000]):
                check(edge <= t < edge + 5000, "late layer frame")
        print(
            f"Paired ARM press and release passed, active right={active}, strip={strip}, keys only={keys_only}"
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


def matrix_sweep(loader, elf, right, strip=0):
    for column in range(8):
        board = Replay(MASK, None, right, keys_only=not strip)
        board.switches = []
        board.limit = 100000
        expected = [bytes(5)]
        for row in range(5):
            start = 12000 + row * 17000
            board.switches.append((start, start + 8000, row, column))
            expected.extend([(1 << (8 * row + column)).to_bytes(5, "little"), bytes(5)])
        uc, run, halt, _ = board.start(loader, elf, False, strip, False)
        uc.emu_start(run, halt - 1, count=30000000)
        check(board.ticks == board.limit, "sweep ended early")
        check(board.rows == expected, f"matrix {right=} {column=} {board.rows}")
        edges = [t for down, up, _, _ in board.switches for t in (down, up)]
        for sent, edge in zip(board.edges[1:], edges, strict=True):
            check(3000 <= sent - edge < 6000, f"sweep delay {sent - edge}")
    print(f"Matrix test {right=} {strip=}, 40 matrix positions pressed and released")


def keys_test(loader, elf, binary):
    image = build(elf, metadata_for(elf), 0, 0)
    interrupted_seal(loader, image)
    loader_decision(loader, image, 200000)
    loader_decision(loader, image, 50000, begin=True, finish_at=90000000)
    for right in [False, True]:
        idle = Replay(MASK, None, right, keys_only=True)
        idle.press = None
        idle.run(loader, elf, 0)
        check(0 < idle.idle_headers <= 24 and idle.longest > 6000, "busy idle link")
        print(f"Keys idle right={right}, {idle.idle_headers} headers after 20 ms")
        for strip in [0, 64]:
            board = Replay(MASK, None, right, keys_only=True)
            board.press = 35000
            board.sleep_case = True
            board.run(loader, elf, 0, inject=True, strip=strip)
            if strip == 0:
                check(board.package == image, "different keys test image")
        matrix_sweep(loader, elf, right)
        paired(loader, elf, binary, 0, right, keys_only=True)
    print(
        f"Keys test package {len(image)} bytes SHA256 {hashlib.sha256(image).hexdigest()}"
    )
    return image


def export(path, image):
    output = Path(path)
    check(output.suffix == ".bin" and not output.is_symlink(), "expected .bin output")
    with output.open("xb") as stream:
        stream.write(image)


if __name__ == "__main__":
    if len(sys.argv) >= 4 and sys.argv[1] == "--service-loader":
        service_loader(sys.argv[2], sys.argv[3:])
        sys.exit(0)
    elf = Path(sys.argv[1]).read_bytes()
    damaged_metadata(elf)
    loader = loader_image(sys.argv[2])
    loader_lighting(loader)
    package = read_file(
        sys.argv[3], "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d"
    )
    loader_decision(loader, package, 50000, begin=True)
    loader_decision(loader, package, 199999)
    for damage in [None, 12, 4096]:
        loader_decision(loader, package, 200000, damage)
    print("Loader window, Begin latch, valid boot and two recovery decisions passed")
    stock_frames(package)
    stock_strip_power(package)
    stock_brightness(package)
    mask = handoff(loader, package)
    compare_matrix(mask, loader, elf, package)
    wired = build(elf, metadata_for(elf), KEY_LED_CURRENT, 0)
    lit = build(elf, metadata_for(elf), KEY_LED_CURRENT, STRIP_LIMIT)
    check(len(lit) == len(wired) == 15872, "scanner trial window")
    check(
        lit[28:4545] == wired[28:4545] and lit[4546:] == wired[4546:],
        "only the strip limit and seal may change",
    )
    bright = build(elf, metadata_for(elf), key_current(FULL), FULL)
    check(
        bright[28:4544] == lit[28:4544]
        and bright[4546:] == lit[4546:]
        and bright[4544:4546] == bytes([255, 255]),
        "stock levels and seal only",
    )
    interrupted_seal(loader, bright)
    loader_decision(loader, bright, 200000)
    loader_decision(loader, bright, 50000, begin=True, finish_at=90000000)
    interrupted_seal(loader, lit)
    loader_decision(loader, lit, 200000)
    loader_decision(loader, lit, 50000, begin=True, finish_at=90000000)
    interrupted_seal(loader, package)
    interrupted_seal(loader, wired)
    geometry = version_reply(loader, package, 0x01000000)
    check(version_reply(loader, wired, VERSION) == geometry, "custom geometry")
    check(
        version_reply(loader, bytes([255]) * 4096, 0xFFFFFFFF) == geometry,
        "erased geometry",
    )
    for damage in [None, 12, 4096, 4356, 4544, len(wired.rstrip(b"\0")) - 1]:
        loader_decision(loader, wired, 200000, damage)
    for image in [package, wired]:
        loader_decision(loader, image, 50000, begin=True, finish_at=199999)
        for finish_at in [200000, 90000000]:
            for damage in [None, 12, 4096, "erased"]:
                loader_decision(loader, image, 50000, damage, True, finish_at)
    print("18 Begin and Finish cases passed, 12 kept serving after simulated repair")
    for extra in range(1, 8):
        board = Replay(mask | (extra << 2), None, bool(extra & 1))
        board.run(loader, elf, 0)
        check(board.reg[RESET] & 0x1C == (extra << 2) & 0x18, "DMA and I2C resets")
    print("Seven additional loader reset masks passed")
    for right in [False, True]:
        board = Replay(mask, None, right)
        board.press = None
        board.run(loader, elf, 0)
        board = Replay(mask, None, right)
        board.switches = [
            (15000, 15500, 0, 0),
            (17500, 31000, 0, 0),
            (23500, 41000, 1, 0),
        ]
        board.run(loader, elf, 0)
        board = Replay(mask, None, right)
        board.press = 35000
        board.sleep_case = True
        board.run(loader, elf, 0)
    print(
        "Both sides woke from sleep by column IRQ and delivered a debounced press and release"
    )
    handler_count = 0
    for start in [mask, 0]:
        for right in [False, True]:
            for strip in [0, STRIP_LIMIT, 64, FULL]:
                for command in [False, True]:
                    board = Replay(start, None, right)
                    board.run(loader, elf, 0, inject=True, strip=strip, command=command)
                    if strip == FULL:
                        check(
                            board.package == bright,
                            "bright package differs from replay",
                        )
                    if strip == STRIP_LIMIT:
                        check(board.package == lit, "strip package differs from replay")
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
        f"32 runtime cases, {handler_count} handler entries and {len(failures)} failures passed"
    )
    for right in [False, True]:
        recovery(loader, elf, right)
    print(
        "Both sides passed transient and repeated failure, second reset stop and cold restart"
    )
    print(
        f"Wired test package {len(wired)} bytes SHA256 {hashlib.sha256(wired).hexdigest()}"
    )
    print(
        f"Strip test package {len(lit)} bytes SHA256 {hashlib.sha256(lit).hexdigest()}"
    )
    print(
        f"Stock levels package {len(bright)} bytes SHA256 {hashlib.sha256(bright).hexdigest()}"
    )
    if len(sys.argv) in (6, 8, 9, 10):
        for right in [False, True]:
            matrix_sweep(loader, elf, right, STRIP_LIMIT)
            matrix_sweep(loader, elf, right, FULL)
        for strip in [0, STRIP_LIMIT, 64, FULL]:
            for active in [False, True]:
                paired(loader, elf, sys.argv[5], strip, active)
    if len(sys.argv) in (8, 9, 10):
        export(
            sys.argv[7], keys_test(loader, Path(sys.argv[6]).read_bytes(), sys.argv[5])
        )
    if len(sys.argv) == 10:
        export(sys.argv[9], bright)
    if len(sys.argv) in (9, 10):
        export(sys.argv[8], lit)
    if len(sys.argv) in (5, 6, 8, 9, 10):
        export(sys.argv[4], wired)
