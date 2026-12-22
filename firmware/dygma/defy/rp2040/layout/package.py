"""Build an offline wired package for the published Defy application loader."""

import struct
import zlib

from check import check

VERSION = 0x00010000
PAGE = 4096
BLOCK = 256


def build(elf, metadata, current, strip):
    ph = struct.unpack_from("<I", elf, 28)[0]
    offset, address, _, size = struct.unpack_from("<4I", elf, ph + 4)
    check(address == 0x10006200 and len(metadata) == 204, "wired layout")
    program = bytearray(512 + size)
    program[256:448] = metadata[:192]
    program[448:450] = bytes([current, strip])
    program[512:] = elf[offset : offset + size]
    seal = bytearray(
        struct.pack("<7I", 1, 28, 0, 0x6000, len(program), zlib.crc32(program), VERSION)
    )
    struct.pack_into("<I", seal, 8, zlib.crc32(seal))
    return (
        bytes(seal).ljust(PAGE, b"\0") + bytes(program) + bytes(-len(program) % BLOCK)
    )


if __name__ == "__main__":
    import sys
    from pathlib import Path
    from check import inspect

    application = Path(sys.argv[1]).read_bytes()
    Path(sys.argv[2]).write_bytes(build(application, inspect(application), 255, 255))
