# /// script
# dependencies = ["unicorn==2.1.4"]
# ///
"""Exercise the 2.6.0 coprocessor reply queue and notifications with a simulated radio."""

import struct
import sys
from binascii import crc_hqx
from itertools import product

from check import check
from replay import RAM, read_file, ring, word
from rf_boot import execute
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
    UC_ARM_REG_R8,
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


def replay(package):
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M4)
    uc.mem_map(RETURN, 0x20000, UC_PROT_READ | UC_PROT_EXEC)
    uc.mem_map(RAM, 0x8000)
    uc.mem_write(APP, package[0x21A60:0x31924])
    uc.reg_write(UC_ARM_REG_SP, RAM + 0x8000)
    uc.mem_write(CONTEXT + 12, struct.pack("<III", TX, 0, BACKEND | 1))
    uc.mem_write(BACKEND, b"\x70\x47")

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
