# /// script
# dependencies = ["unicorn==2.1.4"]
# ///
"""Exercise the 2.6.0 coprocessor reply queue and notifications with a simulated radio."""

import struct
import sys
from binascii import crc_hqx
from itertools import product

from check import check
from replay import FLASH, RAM, SPI, cpu, read_file, ring, word
from rf_boot import configure_bus, execute
from unicorn import (
    UC_ARCH_ARM,
    UC_HOOK_CODE,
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
    UC_ARM_REG_R2,
    UC_ARM_REG_R4,
    UC_ARM_REG_R5,
    UC_ARM_REG_R6,
    UC_ARM_REG_R7,
    UC_ARM_REG_R8,
    UC_ARM_REG_R9,
    UC_ARM_REG_R10,
    UC_ARM_REG_SP,
    UC_CPU_ARM_CORTEX_M4,
)

APP = 0x1C000
BASE = APP - 0x21A60
DISPATCH = BASE + 0x25114
RETURN = 0x10000
BACKEND = 0x11000
CONTEXT = RAM + 0x100
REQUEST = RAM + 0x200
TX = RAM + 0x300
RX = RAM + 0x400
DATA = RAM + 0x500
OUTPUT = RAM + 0x700
REGISTRY = RAM + 0x388C
PIPES = RAM + 0x3BA8


def reply(command, payload):
    data = struct.pack("<2sHH", b"DS", command, 8 + len(payload)) + payload
    return data + struct.pack("<H", crc_hqx(data, 0))


def dispatch(uc, command, argument=0, stop=RETURN):
    uc.mem_write(REQUEST, struct.pack("<HH", 0, command) + bytes(32))
    uc.mem_write(REQUEST + 12, struct.pack("<I", argument))
    uc.reg_write(UC_ARM_REG_R0, CONTEXT)
    uc.reg_write(UC_ARM_REG_R1, REQUEST)
    uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
    execute(uc, DISPATCH, stop, count=20000)


def fill(uc, start, free):
    used = 256 - free
    uc.mem_write(OUTPUT, b"\xa5" * 257)
    uc.mem_write(TX, ring(OUTPUT, used))
    uc.mem_write(TX + 10, struct.pack("<HH", start, (start + used) % 257))
    return b"\xa5" * used


def verify(uc, start, expected, unread, rx=RX):
    check(int.from_bytes(uc.mem_read(rx + 14, 2), "little") == unread, "RF bytes left")
    used = int.from_bytes(uc.mem_read(TX + 14, 2), "little")
    output = uc.mem_read(OUTPUT, 257)
    check(used == len(expected), "wrong reply length")
    check((output + output)[start : start + used] == expected, "RF reply order")


def startup_bus(uc, gpio):
    saved = uc.context_save()
    memory = bytes(uc.mem_read(RAM, 0x8000))
    spis = 0x40003000
    nvic = 0xE000E000
    uc.mem_map(spis, 0x1000)
    uc.mem_map(nvic, 0x1000)
    for busy in (True, False):
        uc.mem_write(RAM, memory)
        uc.context_restore(saved)
        uc.mem_write(CONTEXT, struct.pack("<I", RAM + 0x1600))
        uc.mem_write(REQUEST, struct.pack("<I", RAM + 0x1800))
        uc.mem_write(word(uc, BASE + 0x2BA84) + 4, bytes([busy]))
        uc.reg_write(UC_ARM_REG_R4, CONTEXT)
        uc.reg_write(UC_ARM_REG_R5, REQUEST)
        uc.reg_write(UC_ARM_REG_R10, 0)
        uc.mem_write(spis, b"\xa5" * 0x1000)
        uc.mem_write(gpio, b"\xa5" * 0x1000)
        configure_bus(
            uc, spis, gpio, BASE + 0x2CB30, BASE + (0x2CE38 if busy else 0x2CCF8), busy
        )
        if busy:
            for page in (spis, gpio):
                check(uc.mem_read(page, 0x1000) == b"\xa5" * 0x1000, "busy SPI changed")
            continue
        execute(uc, BASE + 0x2CCF8, BASE + 0x2CD0A)
        check(word(uc, spis + 0x554) == 0, "application SPI format")
    uc.mem_unmap(spis, 0x1000)
    uc.mem_unmap(nvic, 0x1000)
    uc.mem_write(gpio, bytes(0x1000))
    uc.mem_write(RAM, memory)
    uc.context_restore(saved)
    print("Stock SPIS0 pin selection and busy peripheral checks passed")


def startup_pin(uc, spi, pin, gpio):
    saved = uc.context_save()
    driver = word(uc, BASE + 0x2AC78)
    uc.mem_write(driver + 0x9E, b"\x01")
    uc.mem_write(driver + 0x68, b"\xff" * 32)
    uc.mem_write(word(uc, BASE + 0x2AC7C), struct.pack("<I", pin))
    uc.reg_write(UC_ARM_REG_R6, spi)
    uc.reg_write(UC_ARM_REG_R10, 1)
    execute(uc, BASE + 0x2CD0A, BASE + 0x2CD2C)
    check(word(uc, spi + 12) == pin, "SPI ready pointer")
    check(uc.mem_read(spi + 8, 1) == b"\x01", "SPI signalling disabled")
    check(uc.mem_read(pin, 2) == b"\x10\x02", "ready output")
    check(word(uc, gpio + 0x50C) == 1 << 16, "ready initially low")
    check(word(uc, gpio + 0x740) == 3, "ready pin configuration")
    outgoing = RAM + 0x1D00
    uc.mem_write(CONTEXT, struct.pack("<I", spi))
    uc.mem_write(spi + 24, struct.pack("<I", outgoing))
    uc.mem_write(outgoing, ring(outgoing + 32, 0))
    uc.reg_write(UC_ARM_REG_R9, CONTEXT)
    execute(uc, BASE + 0x2CDB6, BASE + 0x29B7C)
    check(uc.reg_read(UC_ARM_REG_R1) == 1, "initial transport state")
    check(uc.mem_read(outgoing + 14, 2) == b"\x02\x00", "initial status length")
    check(uc.mem_read(outgoing + 32, 2) == b"\x02\x82", "initial status")
    uc.context_restore(saved)


def startup_read(uc, spi, gpio, mask, packet, refill):
    incoming, outgoing, event = RAM + 0x1B00, RAM + 0x1D00, RAM + 0x1F00
    uc.mem_write(spi + 16, struct.pack("<I", incoming))
    uc.mem_write(spi + 24, struct.pack("<I", outgoing))
    uc.mem_write(outgoing, ring(outgoing + 32, 0))

    def transfer(data, state, pending, expected):
        uc.mem_write(incoming, ring(incoming + 32, 0))
        uc.mem_write(incoming + 32, data)
        uc.mem_write(event + 4, struct.pack("<I", len(data)))
        uc.mem_write(gpio + 0x508, bytes(8))
        saved = uc.context_save()
        uc.reg_write(UC_ARM_REG_R0, spi)
        uc.reg_write(UC_ARM_REG_R1, event)
        execute(uc, word(uc, BASE + 0x29ED0) & ~1, BASE + 0x29BC6)
        uc.context_restore(saved)
        check(word(uc, gpio + 0x50C) == mask, "completion clear")
        check(word(uc, gpio + 0x508) == 0, "early ready")
        check(uc.mem_read(spi, 1)[0] == state, "transfer state")
        check(uc.mem_read(spi + 46, 1)[0] == pending, "transfer pending")
        active = word(uc, spi + 24)
        check(
            uc.mem_read(active + 14, 2) == struct.pack("<H", len(expected)),
            "reply size",
        )
        check(uc.mem_read(word(uc, active + 4), len(expected)) == expected, "reply")
        uc.reg_write(UC_ARM_REG_R0, spi)
        uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
        execute(uc, word(uc, BASE + 0x29ECC) & ~1, RETURN)
        check(uc.mem_read(spi, 1)[0] == state + 1, "armed state")
        check(word(uc, gpio + 0x508) == (mask if pending or state == 5 else 0), "rearm")

    for _ in range(2):
        transfer(b"\xff\xff", 1, True, b"\x02\x85")
    transfer(b"\x02\x02", 5, False, packet)
    if refill:
        fill(uc, 253, 256)
        execute(uc, BASE + 0x273B8, BASE + 0x27404)
        uc.reg_write(UC_ARM_REG_R5, CONTEXT)
        execute(uc, BASE + 0x264DA, BASE + 0x26570)
    transfer(b"\xff" * len(packet), 1, refill, bytes([2, 0x85 if refill else 0x82]))
    if refill:
        transfer(b"\x02\x02", 5, False, packet)
        transfer(b"\xff" * len(packet), 1, False, b"\x02\x82")
    check(word(uc, word(uc, spi + 40)) == 0, "SPI lock after drain")


def startup_signal(uc, marker):
    spi, pin, lock = RAM + 0x1800, RAM + 0x1900, RAM + 0x1A00
    gpio = 0x50000000
    uc.mem_map(gpio, 0x1000)
    startup_bus(uc, gpio)
    startup_pin(uc, spi, pin, gpio)
    for start, enabled, transport, mode, queued in product(
        (0, 253, 256), (0, 1), (1, 2), (1, 2), (False, True)
    ):
        fill(uc, start, 256)
        if queued:
            execute(uc, BASE + 0x273B8, BASE + 0x27404)
        uc.mem_write(CONTEXT, struct.pack("<I", spi))
        uc.mem_write(spi, bytes(68))
        uc.mem_write(spi, bytes([transport]))
        uc.mem_write(spi + 8, bytes([enabled]))
        uc.mem_write(spi + 12, struct.pack("<I", pin))
        uc.mem_write(spi + 28, struct.pack("<IB", RX, 64))
        uc.mem_write(spi + 40, struct.pack("<I", lock))
        uc.mem_write(pin, bytes([16, mode]))
        uc.mem_write(RX, ring(DATA, 0))
        uc.mem_write(gpio + 0x508, bytes(8))
        uc.reg_write(UC_ARM_REG_R5, CONTEXT)
        execute(uc, BASE + 0x264DA, BASE + 0x26570)
        expected = bytes([len(marker) + 2, 3]) + marker if queued else b""
        check(word(uc, lock) == 0, "SPI lock held")
        mask = 1 << 16 if enabled and mode == 2 else 0
        initial = mask if queued and transport == 2 else 0
        check(word(uc, gpio + 0x508) == initial, "initial ready signal")
        check(word(uc, gpio + 0x50C) == 0, "unexpected ready clear")
        uc.reg_write(UC_ARM_REG_R0, spi)
        uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
        execute(uc, word(uc, BASE + 0x29ECC) & ~1, RETURN)
        check(uc.mem_read(spi, 1)[0] == 2, "SPI state")
        check(word(uc, gpio + 0x508) == (mask if queued else 0), "pending signal")
        clear = mask if transport == 1 and not queued else 0
        check(word(uc, gpio + 0x50C) == clear, "idle signal")
        check(uc.mem_read(spi + 46, 1)[0] == queued, "pending flag")
        check(uc.mem_read(RX + 14, 2) == struct.pack("<H", len(expected)), "SPI size")
        check(uc.mem_read(DATA, len(expected)) == expected, "SPI startup packet")
        verify(uc, start, b"", len(expected))
        if queued:
            startup_read(uc, spi, gpio, mask, expected, transport == 1)
    uc.mem_unmap(gpio, 0x1000)
    print("Stock P0.16 initialisation and 24 SPI read sequences passed")
    print("Stock restart queue to SPI and GPIO passed 48 cases")


def startup_notice(uc):
    saved = uc.context_save()
    memory = bytes(uc.mem_read(RAM, 0x8000))
    uc.reg_write(UC_ARM_REG_SP, RAM + 0x7F00)
    uc.reg_write(UC_ARM_REG_R8, RAM + 0x3B64)
    uc.mem_write(word(uc, BASE + 0x274C8), struct.pack("<I", CONTEXT))
    marker = reply(0x4001, b"")
    for start, free in product((0, 253, 256), range(257)):
        expected = fill(uc, start, free)
        execute(uc, BASE + 0x273B8, BASE + 0x27404)
        if free >= len(marker):
            expected += marker
        verify(uc, start, expected, 0)
    startup_signal(uc, marker)
    uc.mem_write(RAM, memory)
    uc.context_restore(saved)
    print("Stock startup notice passed 771 queue capacity and wrap cases")


def notifications(uc):
    radio, handler, conn = RAM + 0x384C, RAM + 0x3880, RAM + 0x1000
    context, stack = RAM + 0x1300, RAM + 0x7F00
    arena = RAM + 0x1344

    def pointer(addr, value):
        uc.mem_write(addr, struct.pack("<I", value))

    def no_air(uc, address, size, _):
        uc.reg_write(UC_ARM_REG_R0, 0)
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    uc.hook_add(UC_HOOK_CODE, no_air, begin=BASE + 0x2D428, end=BASE + 0x2D428)
    pointer(CONTEXT + 20, (BASE + 0x229A8) | 1)
    pointer(REGISTRY, 1)
    pointer(REGISTRY + 4, BASE + 0x317CC)
    pointer(REGISTRY + 12, handler)
    pointer(REGISTRY + 16, (BASE + 0x21EF0) | 1)
    pointer(handler + 4, RAM + 0x386C)
    pointer(handler + 8, (BASE + 0x21DC4) | 1)
    pointer(arena, conn)
    uc.reg_write(UC_ARM_REG_R4, radio)
    uc.reg_write(UC_ARM_REG_R5, 0)
    uc.reg_write(UC_ARM_REG_R8, RAM + 0x3B64)
    uc.reg_write(UC_ARM_REG_R10, arena)
    uc.reg_write(UC_ARM_REG_SP, stack)
    execute(uc, BASE + 0x27246, BASE + 0x2732A)
    check(word(uc, radio + 4) == conn, "radio context")
    ports = [word(uc, conn + offset) for offset in (8, 12)]
    queues = [word(uc, port + offset) for port in ports for offset in (4, 8)]
    rx = queues[0]
    data = word(uc, rx + 4)
    empty = [uc.mem_read(q, 20) for q in queues]
    for descriptor in empty:
        check(
            struct.unpack_from("<6H", descriptor, 8) == (128, 0, 0, 0, 127, 127),
            "radio ring size",
        )

    pointer(radio + 8, 1)
    pointer(radio + 12, RAM + 0x1500)
    pointer(RAM + 0x1500, radio)
    pointer(RAM + 0x1504, BASE + 0x314A0)
    pointer(radio + 24, REGISTRY)
    pointer(radio + 28, (BASE + 0x21EE4) | 1)
    pointer(conn + 4, 3)
    pointer(conn + 32, radio)
    pointer(conn + 36, (BASE + 0x22094) | 1)
    pointer(context, CONTEXT)
    pointer(stack, REGISTRY)
    uc.reg_write(UC_ARM_REG_R6, context)

    def edge(up):
        pointer(conn + 4, 3 if up else 2)
        uc.reg_write(UC_ARM_REG_R0, radio)
        uc.reg_write(UC_ARM_REG_R1, 1 if up else 2)
        uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
        execute(uc, BASE + 0x22094, RETURN)

    def turns(n):
        for _ in range(n):
            execute(uc, BASE + 0x26570, BASE + 0x26852)

    def seed(n, start=0):
        for q in queues:
            uc.mem_write(
                q + 10, struct.pack("<4H", start, (start + n) % 128, n, 127 - n)
            )

    def check_empty():
        for q, initial in zip(queues, empty, strict=True):
            check(uc.mem_read(q, 20) == initial, "link change left unread bytes")

    def check_events(expected, unread):
        verify(uc, 0, expected, unread, rx)

    cases = 0
    for pipe, command in ((1, 0x1F), (2, 0x211)):
        for n in (11, 65):
            for free in range(257):
                uc.mem_write(PIPES, bytes(40))
                state = PIPES + pipe * 5
                uc.mem_write(state, bytes([pipe, 1, 0, 0, 1]))
                uc.mem_write(data, bytes(range(n)))
                pointer(conn, pipe)
                seed(n)
                fill(uc, 0, free)
                dispatch(uc, command, pipe)
                check(uc.mem_read(state + 4, 1) == b"\0", "notification still latched")
                unread = n - min(n, 64, max(0, free - 8))
                fill(uc, 0, 256)
                turns(4)
                event = reply(0x4011, bytes([pipe])) if unread else b""
                check_events(event, unread)
                cases += 1
    print(f"Coprocessor renewed notifications only for unread bytes in {cases} cases")

    cycles = 0
    for pipe, command in ((1, 0x1F), (2, 0x211)):
        ready = reply(0x4011, bytes([pipe]))
        change = reply(0x4013, bytes([pipe])) + reply(0x4012, bytes([pipe]))
        pointer(conn, pipe)
        state = PIPES + pipe * 5
        for latched, gap, n, rejected in product(
            (False, True), (0, 1, 2, 4), (1, 11, 64, 65, 127), (False, True)
        ):
            uc.mem_write(PIPES, bytes(40))
            uc.mem_write(state, bytes([pipe, 1, 0, 0, 0]))
            fill(uc, 0, 256)
            seed(n, 127)
            if latched:
                turns(4)
                check_events(ready, n)
                fill(uc, 0, 256)
            edge(False)
            check_empty()
            expected = b""
            if rejected:
                dispatch(uc, command, pipe)
                expected = reply(0x8002, b"\x08\x01")
            turns(gap)
            seed(n, 127)
            edge(True)
            check_empty()
            fresh = b"fresh"
            uc.mem_write(data, fresh)
            seed(len(fresh))
            turns(6)
            if gap >= 2:
                expected += change
            if not latched:
                expected += ready
            check_events(expected, len(fresh))
            dispatch(uc, command, pipe)
            check_events(expected + reply(command | 0x8000, fresh), 0)
            fill(uc, 0, 256)
            seed(1)
            turns(4)
            check_events(ready, 1)
            cycles += 1
    print(
        f"Stock disconnect cleared queues but preserved outstanding notifications in {cycles} cases"
    )

    seed(0)
    uc.mem_map(0x10000000, 0x1000)
    for bit in range(64):
        registers = (1 << bit).to_bytes(8, "little")
        uc.mem_write(0x100000A4, registers)
        fill(uc, 0, 256)
        dispatch(uc, 4)
        check_events(reply(0x8004, registers[:6]), 0)
    print("Stock identity response matched the first six register bytes in 64 cases")
    identity = b"ABCDEF"
    uc.mem_write(0x100000A4, identity + bytes(2))
    for state in (1, 2, 3):
        uc.mem_write(handler, bytes([state, 0, 2]))
        fill(uc, 0, 256)
        dispatch(uc, 0x13, 2)
        dispatch(uc, 0x11)
        dispatch(uc, 1)
        dispatch(uc, 4)
        dispatch(uc, 5)
        check_events(
            reply(0x8002, b"\x04\x01")
            + reply(0x8002, b"\x01\x01")
            + reply(0x8001, b"\x01")
            + reply(0x8004, identity)
            + reply(0x8005, bytes(8)),
            0,
        )
    print(
        "Active radio rejected repeated setup and answered all three startup queries in three states"
    )
    queries = ((1, b"\x01"), (4, identity), (5, bytes(8)))
    for start in range(257):
        for free in (*range(40), 256):
            expected = fill(uc, start, free)
            for command, payload in queries:
                dispatch(uc, command)
                frame = reply(command | 0x8000, payload)
                if len(expected) + len(frame) <= 256:
                    expected += frame
                elif len(expected) + 10 <= 256:
                    expected += reply(0x8002, b"\x01\x00")
            verify(uc, start, expected, 0, rx)
    print("Stock recovery queries preserved frame order across 10537 queue layouts")

    for start in range(257):
        for free in range(16):
            expected = fill(uc, start, free)
            dispatch(uc, 5)
            if free >= 10:
                expected += reply(0x8002, b"\x01\x00")
            verify(uc, start, expected, 0, rx)
            drained = (start + len(expected)) % 257
            uc.mem_write(TX + 10, struct.pack("<4H", drained, drained, 0, 256))
            dispatch(uc, 1)
            verify(uc, drained, reply(0x8001, b"\x01"), 0, rx)
    print("Stock status recovered after draining 4112 full or nearly full queues")

    uc.mem_map(0x40001000, 0x1000)
    uc.mem_map(0x4001F000, 0x1000)
    uc.mem_map(0xE000E000, 0x1000)
    execute(uc, BASE + 0x2E5D6, BASE + 0x2E5D8)
    uc.reg_write(UC_ARM_REG_R4, word(uc, BASE + 0x2D28C))
    execute(uc, BASE + 0x2D1A6, BASE + 0x2D1A8)
    driver = word(uc, RAM + 0x3D50)
    check(driver == RAM + 0x3DBC, "radio driver instance")
    for offset in (0x2DF70, 0x30758, 0x3073C, 0x2CF44, 0x2F458, 0x2755C, 0x307BC):
        uc.hook_add(UC_HOOK_CODE, no_air, begin=BASE + offset, end=BASE + offset)

    def call(offset):
        uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
        execute(uc, BASE + offset, RETURN)

    uc.reg_write(UC_ARM_REG_R0, word(uc, BASE + 0x2D294))
    call(0x30084)
    pointer(RAM + 0x3D78, 1)
    pointer(RAM + 0x3D7C, 1)

    def change_address(address, busy):
        check(uc.mem_read(driver + 0x15, 1)[0] == busy, "radio driver flag")
        previous = word(uc, 0x40001520)
        fill(uc, 0, 256)
        dispatch(uc, 0x219, address)
        check_events(reply(0x8002, b"\x0b\x01" if busy else b"\0\0"), 0)
        check(
            word(uc, RAM + 0x3DAC) == (0x12345678 if busy else address),
            "radio address shadow",
        )
        check((word(uc, 0x40001520) == previous) == busy, "radio address register")

    change_address(0x12345678, False)
    call(0x2D2A4)
    manager = RAM + 0x3870
    uc.mem_write(manager + 1, b"\x01")
    change_address(0xAABBCCDD, True)
    status = reply(0x8002, bytes(2))
    marker = reply(0x8004, identity)
    for start in (0, 251):
        for free in range(257):
            uc.mem_write(handler, bytes([2, 0, 2]))
            expected = fill(uc, start, free)
            dispatch(uc, 0x12)
            check(uc.mem_read(handler, 1)[0] == 3, "disable lost with a full queue")
            if free >= len(status):
                expected += status
            dispatch(uc, 4)
            if len(expected) + len(marker) <= 256:
                expected += marker
            elif len(expected) + len(status) <= 256:
                expected += reply(0x8002, b"\x01\x00")
            verify(uc, start, expected, 0, rx)
            fill(uc, start, 256)
            dispatch(uc, 4)
            dispatch(uc, 0x13, 2)
            verify(uc, start, marker + reply(0x8002, b"\x04\x01"), 0, rx)
    print("Stock disable and identity ordering passed across 514 queue layouts")

    for state in (0, 1, 3, 2):
        uc.mem_write(handler, bytes([state, 0, 2]))
        fill(uc, 0, 256)
        dispatch(uc, 0x12)
        check_events(reply(0x8002, b"\0\0" if state == 2 else b"\x02\x01"), 0)
        check(
            uc.mem_read(handler, 1)[0] == (3 if state == 2 else state), "disable state"
        )

    def service():
        execute(uc, BASE + 0x26138, BASE + 0x26184)

    def select_role(busy):
        fill(uc, 0, 256)
        dispatch(uc, 0x13, 2)
        check_events(reply(0x8002, b"\x04\x01" if busy else b"\0\0"), 0)

    service()
    check(uc.mem_read(handler, 1)[0] == 3, "disable completed with active role")
    check(uc.mem_read(REGISTRY, 1)[0] == 2, "role still running")
    check(uc.mem_read(driver + 2, 1)[0] == 1, "driver stop not requested")
    change_address(0xAABBCCDD, True)
    select_role(True)
    fill(uc, 0, 256)
    call(0x2EB60)
    check(uc.mem_read(driver + 0x15, 1)[0] == 0, "driver still active")
    check(uc.mem_read(RAM + 0x3E1C, 1)[0] == 5, "expected stop event")
    service()
    check(uc.mem_read(REGISTRY, 1)[0] == 2, "role stopped before callback")
    check_events(b"", 0)
    select_role(True)
    fill(uc, 0, 256)
    call(0x27594)
    check(uc.mem_read(manager + 1, 2) == bytes(2), "stop callback not delivered")
    service()
    check(word(uc, REGISTRY) == 0, "role still registered")
    check_events(b"", 0)
    select_role(True)
    fill(uc, 0, 256)
    service()
    check(uc.mem_read(handler, 1)[0] == 0, "disable did not complete")
    check_events(b"", 0)
    select_role(False)
    fill(uc, 0, 256)
    dispatch(uc, 0x217, 8)
    check_events(reply(0x8002, b"\0\0"), 0)
    change_address(0xAABBCCDD, False)
    print(
        "Stock driver finished disable through its event queue before accepting role, power and address"
    )

    fill(uc, 0, 256)
    dispatch(uc, 3, stop=BASE + 0x21DB2)
    check(word(uc, 0xE000ED0C) == 0x05FA0004, "coprocessor reset request")
    check_events(b"", 0)
    print("Stock command 0003 requested a coprocessor reset without an acknowledgement")


def scanner_bus(package):
    base = FLASH + 0x5000
    for start, stop, pin, mode in (
        (0x15624, 0x15644, 18, 0),
        (0x1628C, 0x162B0, 21, 1),
    ):
        uc = cpu()
        uc.mem_write(base, package)
        uc.mem_map(SPI, 0x4000)
        config = uc.reg_read(UC_ARM_REG_SP) + 8
        execute(uc, base + start, base + stop)
        check(word(uc, config + 4) == 2000000, "SPI rate")
        check(uc.mem_read(config + 12, 1)[0] == pin, "SPI chip select")
        uc.mem_write(CONTEXT + 4, struct.pack("<I", REQUEST))
        uc.mem_write(REQUEST + 8, struct.pack("<I", SPI))
        uc.reg_write(UC_ARM_REG_R0, CONTEXT)
        uc.reg_write(UC_ARM_REG_R1, config + 4)
        uc.reg_write(UC_ARM_REG_R2, OUTPUT)
        execute(uc, base + 0x44C0, base + 0x44EE)
        for previous in (0xB07, 0xB87):
            saved = uc.context_save()
            uc.mem_write(SPI, struct.pack("<II", previous, 2))
            execute(uc, base + 0x44F2, base + 0x453A)
            updated = previous ^ word(uc, SPI + 0x1000)
            check(updated == 0xB07 | (mode << 7), f"GPIO {pin} SPI format {updated:#x}")
            uc.context_restore(saved)
    print("Stock scanner selects mode 0 for radio and mode 1 for Neuron")


def radio_cpu(package):
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M4)
    uc.mem_map(RETURN, 0x20000, UC_PROT_READ | UC_PROT_EXEC)
    uc.mem_map(RAM, 0x8000)
    uc.mem_write(APP, package[0x21A60:0x31924])
    uc.reg_write(UC_ARM_REG_SP, RAM + 0x8000)
    return uc


def status_startup(uc, driver, enabled, first_write):
    rtc = 0x40011504
    uc.mem_map(0x40011000, 0x1000)
    uc.reg_write(UC_ARM_REG_R8, RAM + 0x5000)
    execute(uc, BASE + 0x25D96, BASE + 0x25DD2)
    deadline = word(uc, driver + 20)
    check(word(uc, deadline) == 5 * 32768, "unexpected status period")
    if first_write:
        return
    for register, value in (
        (6, 0x70),
        (6, 0x70),
        (5, 0x44),
        (4, 0x79),
        (2, 0x8C),
        (1, 0xC8),
        (0, 0xC0),
    ):
        execute(uc, BASE + 0x260C4, BASE + 0x26138)
        check(uc.mem_read(driver + 4, 2) == bytes([2, 2]), "expected status write")
        check(uc.mem_read(driver + 11, 1) == bytes([register]), "startup register")
        check(uc.mem_read(driver + 15, 1) == bytes([value]), "startup value")
        uc.mem_write(driver + 4, bytes([1]))
        execute(uc, BASE + 0x260C4, BASE + 0x26138)
    execute(uc, BASE + 0x260C4, BASE + 0x26138)
    check(uc.mem_read(driver + 4, 2) == bytes([2, 3]), "startup masked update")
    check(uc.mem_read(driver + 11, 2) == bytes([0, 0x7F]), "startup register mask")
    check(uc.mem_read(driver + 15, 1) == bytes([0x80]), "startup register bit")
    uc.mem_write(driver + 4, bytes([1]))
    execute(uc, BASE + 0x260C4, BASE + 0x26138)
    check(uc.mem_read(driver + 7, 1) == bytes([1]), "periodic update disabled")
    if not enabled:
        uc.mem_write(driver + 7, bytes([0]))
    uc.ctl_flush_tb()
    period = 5 * 32768
    for tick, state in ((period - 1, 1), (period, 2 if enabled else 1)):
        uc.mem_write(rtc, struct.pack("<I", tick))
        execute(uc, BASE + 0x260C4, BASE + 0x26122)
        check(uc.mem_read(driver + 4, 1) == bytes([state]), "status timer boundary")
    check(word(uc, deadline) == 2 * period, "status timer rearm")


def voltage_query(uc, expected):
    saved = uc.context_save()
    uc.reg_write(UC_ARM_REG_R5, OUTPUT)
    uc.mem_write(OUTPUT + 4, bytes([0xAA, 0xAA]))
    execute(uc, BASE + 0x22CE4, BASE + 0x22B14)
    check(uc.reg_read(UC_ARM_REG_R6) == int(expected is None), "voltage result")
    if expected is not None:
        check(
            uc.mem_read(OUTPUT + 4, 2) == struct.pack("<H", expected), "voltage reply"
        )
    uc.context_restore(saved)


def voltage_sample(uc, index, raw, expected, notify, channel=1, *, query=True):
    saved = uc.context_save()
    state = RAM + 0x37C8
    provider = word(uc, state + 16)
    device = word(uc, provider)
    uc.mem_write(state + 8, bytes([0]))
    if index < 2:
        paths = ((0x19, 0x2C142, 0x2C192), (0x27, 0x23C68, 0x23BF8))
        offset, start, stop = paths[index]
        uc.mem_write(device + offset, struct.pack("<H", raw))
        uc.reg_write(UC_ARM_REG_R4, device)
        execute(uc, BASE + start, BASE + stop)
    else:
        uc.mem_write(DATA, bytes([raw]))
        uc.reg_write(UC_ARM_REG_R0, device)
        uc.reg_write(UC_ARM_REG_R1, channel)
        uc.reg_write(UC_ARM_REG_R2, DATA)
        uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
        callback = word(uc, word(uc, device + 4) + 0x2C)
        execute(uc, callback & ~1, RETURN)
    check(uc.mem_read(state + 8, 1) == bytes([notify]), "voltage notification flag")
    if notify:
        check(uc.mem_read(state + 2, 2) == struct.pack("<H", expected), "voltage event")
    if query:
        voltage_query(uc, expected)
    uc.context_restore(saved)


def power_cpu(package, providers):
    uc = radio_cpu(package)
    for page in (0x40004000, 0x50000000, 0xE000E000):
        uc.mem_map(page, 0x1000)
    uc.mem_write(RAM + 0x1344, struct.pack("<I", RAM + 0x4000))
    uc.reg_write(UC_ARM_REG_R10, RAM + 0x1344)
    uc.reg_write(UC_ARM_REG_R7, RAM + 0x3B98)
    uc.reg_write(UC_ARM_REG_SP, RAM + 0x7F00)
    if providers:
        uc.reg_write(UC_ARM_REG_R7, 1)
        uc.reg_write(UC_ARM_REG_R5, 2)
        uc.reg_write(UC_ARM_REG_R8, RAM + 0x5000)
        execute(uc, BASE + 0x259F6, BASE + 0x25A2E)
        execute(uc, BASE + 0x25A9A, BASE + 0x25D5A)
    return uc


def twim_irq(uc, source, length, *, rx=False, suspend=False):
    twim = 0x40004000

    def put(offset, value):
        uc.mem_write(twim + offset, struct.pack("<I", value))

    put(0x53C if rx else 0x54C, 0 if source else length)
    put(0x124, int(bool(source)))
    put(0x4C4, source)
    put(0x104 if source or not suspend else 0x148, 1)
    saved = uc.context_save()
    uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
    execute(uc, BASE + 0x29998, RETURN)
    uc.context_restore(saved)
    put(0x4C4, 0)


def provider_selection(package, present, expected, *, wrong_id=False, error=2):
    uc = power_cpu(package, True)
    rtc = 0x40011000
    uc.mem_map(rtc, 0x1000)
    state = RAM + 0x37C8
    twim = 0x40004000
    probes = []
    writes = {}
    for tick in range(4000):
        uc.mem_write(rtc + 0x504, struct.pack("<I", tick * 32))
        execute(uc, BASE + 0x25FEC, BASE + 0x260C4)
        provider = word(uc, state + 16)
        device = word(uc, provider)
        tx = word(uc, twim + 8)
        rx = word(uc, twim)
        if tx or rx:
            address = word(uc, twim + 0x588)
            check(address in (0x36, 0x55) and tx != rx, "unexpected voltage transfer")
            uc.mem_write(twim, bytes(12))
            length = word(uc, twim + (0x538 if rx else 0x548))
            payload = uc.mem_read(word(uc, twim + 0x544), word(uc, twim + 0x548))
            reg = payload[0]
            if tx and (address, bytes(payload)) in (
                (0x36, b"\x21"),
                (0x55, b"\x00\x01\x00"),
            ):
                probes.append(address)
            if tx and address == 0x36 and length == 3:
                writes[reg] = bytes(payload[1:])
            if rx:
                check(length == 2 and address == present, "unexpected voltage receive")
                if address == 0x36:
                    value = (
                        struct.pack("<H", 0x4030 if wrong_id else 0x4031)
                        if reg == 0x21
                        else writes[reg]
                    )
                else:
                    step = uc.mem_read(device + 1, 1)[0]
                    registers = {
                        0: 0xFFA5,
                        0x40: 0x221 if wrong_id else 0x220,
                        0x3A: 0 if step >= 0x1B else 0x400,
                        0x3C: 2000,
                        0x12: 0,
                    }
                    value = struct.pack("<H", registers[reg])
                uc.mem_write(word(uc, twim + 0x534), value)
            twim_irq(
                uc,
                0 if present == address else error,
                length,
                rx=bool(rx),
                suspend=word(uc, twim + 0x200) == 0x100,
            )
        if uc.mem_read(state, 1)[0] == 6:
            break
    else:
        raise ValueError("voltage provider did not become ready")
    first = [0x36] * (1 if present == 0x36 else 3)
    second = [0x55] * (1 if present == 0x55 else 3)
    check(
        probes == (first if expected == 2 else first + second), f"probe order {probes}"
    )
    uc.reg_write(UC_ARM_REG_R5, OUTPUT)
    execute(uc, BASE + 0x22D40, BASE + 0x22B14)
    check(
        uc.reg_read(UC_ARM_REG_R6) == 0 and uc.mem_read(OUTPUT + 4, 1)[0] == expected,
        "provider mode getter",
    )
    execute(uc, BASE + 0x26018, BASE + 0x26050)
    check(
        uc.mem_read(uc.reg_read(UC_ARM_REG_SP) + 0x14, 1)[0] == expected,
        "provider mode event",
    )

    if present is None and error == 2:
        comparator_sweep(uc, tick)
    elif expected != 1:
        for source, failures in product((1, 2, 4), (2, 3)):
            saved = uc.context_save()
            ram = bytes(uc.mem_read(RAM, 0x8000))
            regs = bytes(uc.mem_read(twim, 0x1000))
            failed_measurement(uc, tick, expected, source, failures)
            uc.context_restore(saved)
            uc.mem_write(RAM, ram)
            uc.mem_write(twim, regs)


def comparator_sweep(uc, tick):
    comp = 0x40013000
    uc.mem_map(comp, 4096)
    saved = uc.context_save()
    ram = bytes(uc.mem_read(RAM, 0x8000))
    for reference, threshold in product((2, 4), range(65)):
        if reference == 2 and threshold == 64:
            continue
        uc.context_restore(saved)
        uc.mem_write(RAM, ram)
        uc.mem_write(comp, bytes(4096))
        comparator_measurement(uc, tick, reference, threshold)


def comparator_measurement(uc, tick, reference, threshold):
    state = RAM + 0x37C8
    comp = 0x40013000
    uc.mem_write(state, bytes([1, 2]))
    uc.ctl_flush_tb()
    delay = 3072 if (reference, threshold) == (4, 51) else 0
    ready_at = None
    observed = []
    for step in range(delay + 256):
        uc.mem_write(0x40011504, struct.pack("<I", (tick + step) * 32))
        execute(uc, BASE + 0x25F9E, BASE + 0x260C4)
        if word(uc, comp):
            selector = word(uc, comp + 0x508)
            raw = word(uc, comp + 0x530) & 63
            if not observed:
                ready_at = step
            observed.append((selector, raw))
            check(word(uc, comp + 0x504) == 1, "comparator input")
            check(word(uc, comp + 0x530) == raw * 257, "comparator thresholds")
            high = selector != reference or raw < threshold
            uc.mem_write(comp, bytes(4))
            uc.mem_write(comp + 0x400, struct.pack("<I", high))
            uc.mem_write(comp + 0x100, struct.pack("<I", 1))
        if ready_at is not None and step < ready_at + delay:
            check(word(uc, comp + 0x100) == 1 and len(observed) == 1, "lost ready")
            check(uc.mem_read(state, 1)[0] == 1, "early measurement")
            continue
        if word(uc, comp + 0x100):
            saved = uc.context_save()
            uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
            execute(uc, BASE + 0x29490, RETURN)
            uc.context_restore(saved)
        if uc.mem_read(state, 1)[0] == 3:
            break
    else:
        raise ValueError("comparator did not finish")
    raw = max(0, threshold - 1)
    expected = [(2, 63)] if reference == 4 else []
    expected.extend((reference, value) for value in range(63, raw - 1, -1))
    check(
        observed == expected, f"comparator sequence {reference} {threshold}: {observed}"
    )
    scale = 2400 if reference == 2 else 3180
    mv = ((raw + 1) * scale // 63) * 1000 // 680
    check(uc.mem_read(state + 2, 2) == struct.pack("<H", mv), "comparator event")
    voltage_query(uc, mv)


def failed_measurement(uc, tick, mode, source, failures):
    state = RAM + 0x37C8
    twim = 0x40004000
    index = mode - 2
    uc.ctl_flush_tb()
    voltage_sample(uc, index, (48640, 3800)[index], 3800, True)
    uc.mem_write(state + 8, bytes(1))
    uc.mem_write(state, bytes([1, 2]))
    uc.ctl_flush_tb()
    attempts = 0
    for i in range(32):
        uc.mem_write(0x40011504, struct.pack("<I", tick * 32 + 32768 + i * 32))
        execute(uc, BASE + 0x25FEC, BASE + 0x260C4)
        if uc.mem_read(state, 1)[0] == 2:
            check(failures == 3 and attempts == 3, "early provider change")
            voltage_query(uc, 3800)
            execute(uc, BASE + 0x25FEC, BASE + 0x260C4)
            check(
                word(uc, word(uc, state + 16)) == RAM + (0x37E8, 0x37DC)[index],
                "wrong fallback",
            )
            voltage_query(uc, 0)
            return
        if uc.mem_read(state, 1)[0] == 3:
            check(failures == 2 and attempts == 3, "unexpected voltage event")
            voltage_query(uc, 3900)
            return
        rx = word(uc, twim)
        if rx or word(uc, twim + 8):
            uc.mem_write(twim, bytes(12))
            reg = uc.mem_read(word(uc, twim + 0x544), 1)[0]
            check(reg == (9, 8)[index], "unexpected voltage register")
            length = word(uc, twim + (0x538 if rx else 0x548))
            fault = 0
            if rx:
                voltage_query(uc, 3800)
                attempts += 1
                if attempts <= failures:
                    fault = source
                else:
                    uc.mem_write(
                        word(uc, twim + 0x534), struct.pack("<H", (49920, 3900)[index])
                    )
            twim_irq(
                uc, fault, length, rx=bool(rx), suspend=word(uc, twim + 0x200) == 0x100
            )
    raise ValueError("voltage retry did not finish")


def status_interrupt(uc, driver, fault, cached, index):
    phase, error = fault
    twim = 0x40004000

    def dispatch():
        execute(uc, BASE + 0x260C4, BASE + 0x26138)

    def irq(step, length, *, rx=False, suspend=False):
        source = error if phase == step else 0
        twim_irq(uc, source, length, rx=rx, suspend=suspend)
        result = {0: 1, 1: 4, 2: 2, 4: 3}[source]
        check(uc.mem_read(driver + 9, 1) == bytes([result]), "TWIM1 completion")
        check(not uc.mem_read(driver + 6, 1)[0], "status driver still pending")

    uc.ctl_flush_tb()
    if phase in ("startup", "timeout"):
        dispatch()
        dispatch()
        if phase == "timeout":
            for tick, expected in ((3276, (3, 2)), (3277, (2, 3))):
                uc.mem_write(0x40011504, struct.pack("<I", tick))
                dispatch()
                check(
                    uc.mem_read(RAM + 0x3838, 2) == bytes(expected), "startup timeout"
                )
                check(uc.mem_read(driver + 6, 1) == bytes([1]), "pending transfer lost")
            return
        irq("startup", 2)
        dispatch()
        dispatch()
        check(uc.mem_read(RAM + 0x3838, 2) == bytes([2, 3]), "startup did not advance")
        return
    uc.mem_write(driver + 13, bytes([0x12]))
    dispatch()
    irq("select", 1, suspend=True)
    dispatch()
    check(word(uc, twim + 0x534) == driver + 13, "missing masked read")
    if phase != "read":
        uc.mem_write(driver + 13, bytes([0x35]))
    irq("read", 1, rx=True)
    dispatch()
    dispatch()
    expected = 0x92 if phase == "read" else 0xB5
    check(
        uc.mem_read(word(uc, twim + 0x544), 2) == bytes([0, expected]), "masked write"
    )
    irq("write", 2)
    dispatch()
    dispatch()
    irq("poll selector", 1, suspend=True)
    dispatch()
    if phase != "poll read":
        uc.mem_write(driver + 13, bytes([0x10]))
    if phase == "poll read":
        previous = 0 if cached is None else 0x2B9C8 + 2 * cached
    else:
        previous = 0
    uc.mem_write(RAM + 0x383C, struct.pack("<I", previous))
    if phase == "poll read":
        uc.ctl_flush_tb()
        voltage_query(uc, None)
        for _ in range(index + 1):
            execute(uc, BASE + 0x266DA, BASE + 0x260C4)
        if index < 2:
            voltage_sample(uc, index, (48640, 3800)[index], 3800, True)
        else:
            voltage_sample(uc, index, 50, 3785, True)
    irq("poll read", 1, rx=True)
    if phase == "poll read":
        dispatch()
        check(word(uc, RAM + 0x383C) == previous, "failed poll replaced charge status")
        uc.reg_write(UC_ARM_REG_R5, OUTPUT)
        uc.mem_write(OUTPUT + 4, bytes([0xAA]))
        execute(uc, BASE + 0x22CA6, BASE + 0x22B14)
        check(uc.reg_read(UC_ARM_REG_R6) == 0, "status query rejected")
        expected = 255 if cached is None else cached
        check(uc.mem_read(OUTPUT + 4, 1) == bytes([expected]), "cached status")
        voltage_query(uc, 3800 if index < 2 else 3785)
        if index < 2:
            for mv in (3749, 3750, 3850, 3851):
                raw = (mv * 64 + 4) // 5 if index == 0 else mv
                voltage_sample(uc, index, raw, mv, abs(mv - 3800) > 50)
                voltage_sample(
                    uc, index, (48640, 3800)[index], 3800, abs(mv - 3800) > 50
                )
            for query in (False, True):
                voltage_sample(
                    uc, index, (49024, 3830)[index], 3830, False, query=query
                )
                voltage_sample(uc, index, (49408, 3860)[index], 3860, not query)
                voltage_sample(uc, index, (48640, 3800)[index], 3800, True)
        elif cached is None and error == 1:
            for channel, scale in ((1, 3180), (2, 2400)):
                for raw in range(64):
                    mv = ((raw + 1) * scale // 63) * 1000 // 680
                    voltage_sample(uc, index, raw, mv, True, channel)
    else:
        uc.ctl_flush_tb()
        execute(uc, BASE + 0x260C4, BASE + 0x24F58)
        check(word(uc, RAM + 0x383C) != previous, "missing charge status")


def power_bus(
    package,
    result=0,
    sample=0,
    *,
    busy=False,
    enabled=True,
    fault=None,
    cached=0,
    index=0,
):
    twim = 0x40004000
    gpio = 0x50000000
    uc = power_cpu(package, fault and fault[0] == "poll read")
    if busy:
        uc.mem_write(RAM + 0x3B18, bytes([1]))
    execute(uc, BASE + 0x25D5A, BASE + (0x25DD2 if busy else 0x25D96))
    driver = word(uc, RAM + 0x138C)
    if busy:
        check(not driver and not any(uc.mem_read(twim, 4096)), "busy TWIM1 claimed")
        return
    check(word(uc, driver) == word(uc, RAM + 0x3B98), "unexpected status bus")
    for offset, expected in (
        (0x500, 6),
        (0x508, 5),
        (0x50C, 4),
        (0x524, 0x01980000),
    ):
        check(word(uc, twim + offset) == expected, f"TWIM1 setup {offset:#x}")
    for pin in (4, 5):
        check(word(uc, gpio + 0x700 + 4 * pin) == 0x60C, "power bus pin mode")
    status_startup(uc, driver, enabled, fault and fault[0] in ("startup", "timeout"))
    if fault is not None:
        return status_interrupt(uc, driver, fault, cached, index)
    if not enabled:
        check(not word(uc, twim + 8), "disabled periodic transfer")
        return
    bus = word(uc, driver)
    uc.reg_write(UC_ARM_REG_R8, RAM + 0x5000)
    saved = uc.context_save()

    def complete(resume, stop):
        uc.context_restore(saved)
        uc.reg_write(UC_ARM_REG_R4, driver)
        execute(uc, BASE + resume, BASE + stop)
        uc.mem_write(bus + 6, bytes([0]))
        uc.mem_write(RAM + 0x3970 + 0x34 + 0x2F, bytes([0]))
        uc.reg_write(UC_ARM_REG_R0, driver)
        uc.reg_write(UC_ARM_REG_R1, result)
        execute(uc, word(uc, bus + 16) & ~1, BASE + 0x21E6A)

    def transmit(stop, payload, shorts):
        uc.mem_write(twim + 8, bytes(4))
        execute(uc, BASE + 0x260C4, BASE + stop)
        check(word(uc, twim + 0x588) == 0x6A, "status address")
        check(word(uc, twim + 0x200) == shorts, "status TX shortcut")
        check(
            word(uc, twim + 8) == 1 and word(uc, twim + 0x548) == len(payload),
            "status TX",
        )
        check(
            uc.mem_read(word(uc, twim + 0x544), len(payload)) == payload,
            "status data",
        )

    transmit(0x2BBB2, bytes([0]), 0x100)
    complete(0x26EFA, 0x265B4)
    execute(uc, BASE + 0x260C4, BASE + 0x2A4F2)
    check(word(uc, twim + 0x588) == 0x6A, "status RX address")
    check(word(uc, twim) == 1 and word(uc, twim + 0x538) == 1, "status RX")
    check(word(uc, twim + 0x534) == driver + 13, "status destination")
    uc.mem_write(driver + 13, bytes([sample]))
    complete(0x26ADE, 0x2611C)
    execute(uc, BASE + 0x260C4, BASE + 0x2611C)
    transmit(0x2A710, bytes([0, sample | 0x80]), 0x200)


def replay(package):
    scanner_bus(package)
    for error in (1, 2, 4):
        provider_selection(package, None, 1, error=error)
    for address, mode in ((0x36, 2), (0x55, 3)):
        provider_selection(package, address, mode)
        provider_selection(package, address, 1, wrong_id=True)
    print(
        "Stock voltage selection passed seven cases, 12 measurement retries and 129 comparator sweeps"
    )
    power_bus(package, fault=(None, 0))
    power_bus(package, fault=("timeout", 0))
    for fault in product(
        ("startup", "select", "read", "write", "poll selector"), (1, 2, 4)
    ):
        power_bus(package, fault=fault)
    for error, cached, index in product((1, 2, 4), (None, 0, 1, 2, 3), range(3)):
        power_bus(package, fault=("poll read", error), cached=cached, index=index)
    print("Stock TWIM1 control, startup timeout and 60 transfer errors passed")
    print("Three voltage providers, notification boundaries and 128 conversions passed")
    power_bus(package, busy=True)
    power_bus(package, enabled=False)
    for result, sample in product((0, 1), range(256)):
        power_bus(package, result, sample)
    print(
        "Stock TWIM1 startup, busy and disabled controls and 512 timed updates passed"
    )
    uc = radio_cpu(package)
    uc.mem_write(CONTEXT + 12, struct.pack("<III", TX, 0, BACKEND | 1))
    uc.mem_write(BACKEND, b"\x70\x47")

    startup_notice(uc)

    def backend(uc, address, size, _):
        command = int.from_bytes(uc.mem_read(REQUEST + 2, 2), "little")
        if command in (0x1F, 0x211):
            out = uc.reg_read(UC_ARM_REG_R2)
            uc.mem_write(out + 4, bytes([1 if command == 0x1F else 2]))
            uc.mem_write(out + 8, struct.pack("<I", RX))
            uc.reg_write(UC_ARM_REG_R0, 0)
        else:
            check(command in (0x17, 0x18), "unexpected RF callback")
            uc.reg_write(UC_ARM_REG_R0, status)

    uc.hook_add(UC_HOOK_CODE, backend, begin=BACKEND, end=BACKEND)
    cases = 0
    pressure = 0
    marker = reply(0x8001, b"\x01")
    for read, write in ((0x1F, 0x17), (0x211, 0x18)):
        for n in (0, 1, 11, 63, 64):
            data = bytes(range(n))
            for status in (0, 2):
                expected = (
                    reply(read | 0x8000, data)
                    + marker
                    + reply(0x8002, struct.pack("<H", status))
                    + marker
                )
                for start in range(257):
                    uc.mem_write(DATA, data)
                    uc.mem_write(RX, ring(DATA, n))
                    fill(uc, start, 256)
                    for command in (read, 1, write, 1):
                        dispatch(uc, command)
                    verify(uc, start, expected, 0)
                    cases += 1
        for command, n, status in (
            (read, 11, 0),
            (read, 65, 0),
            (write, 0, 0),
            (write, 0, 2),
        ):
            data = bytes(range(n))
            for start in (0, 7, 256):
                for free in range(257):
                    uc.mem_write(DATA, data)
                    uc.mem_write(RX, ring(DATA, n))
                    expected = fill(uc, start, free)
                    dispatch(uc, command)
                    dispatch(uc, 1)
                    taken = 0
                    if command == read and free >= 8:
                        taken = min(n, 64, free - 8)
                        expected += reply(read | 0x8000, data[:taken])
                    elif command == write and free >= 10:
                        expected += reply(0x8002, struct.pack("<H", status))
                    if len(expected) + len(marker) <= 256:
                        expected += marker
                    verify(uc, start, expected, n - taken)
                    while taken < n:
                        fill(uc, start, 256)
                        dispatch(uc, read)
                        chunk = data[taken : taken + 64]
                        taken += len(chunk)
                        verify(uc, start, reply(read | 0x8000, chunk), n - taken)
                    pressure += 1
    print(
        f"Coprocessor queued reads and write acknowledgements before status replies in {cases} cases"
    )
    print(f"Coprocessor reply capacity and fragmented reads passed in {pressure} cases")
    notifications(uc)


if __name__ == "__main__":
    replay(
        read_file(
            sys.argv[1],
            "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d",
        )
    )
