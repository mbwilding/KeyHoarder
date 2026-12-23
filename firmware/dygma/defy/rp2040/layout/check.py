"""Check the inspection ELF without extracting or installing an image."""

import struct
import sys
from pathlib import Path


def check(condition, message):
    if not condition:
        raise ValueError(message)


def _measure(data):
    check(data[:6] == b"\x7fELF\x01\x01", "expected little endian ELF32")
    check(struct.unpack_from("<HH", data, 16) == (2, 40), "expected ARM executable")
    entry, ph, sh = struct.unpack_from("<III", data, 24)
    stride, count, section_size, sections, strings = struct.unpack_from("<5H", data, 42)
    check((stride, count, section_size) == (32, 3, 40), "unexpected segment layout")
    regions = [
        (0x10006200, 0x1003AEE4, 5),
        (0x200000C0, 0x2003C000, 6),
        (0x2003C000, 0x20040000, 6),
    ]
    sizes = []
    for index, (start, end, flags) in enumerate(regions):
        kind, offset, va, pa, disk, size, mode, _ = struct.unpack_from(
            "<8I", data, ph + stride * index
        )
        check(
            kind == 1 and mode == flags and va == pa == start,
            f"unexpected segment {index}",
        )
        check(0 < size <= end - start, f"segment {index} exceeds budget")
        check(disk == (size if index == 0 else 0), "unexpected initialised memory")
        if index == 0:
            code_start, code_end = offset, offset + disk
            check(code_end <= len(data), "truncated code")
            check(
                entry & 1 and start <= entry - 1 < start + size,
                "invalid inspection entry",
            )
        sizes.append(size)
    check(sizes[2] == 16384, "stack reservation changed")

    def section(i):
        _, _, _, _, pos, length = struct.unpack_from("<6I", data, sh + section_size * i)
        check(pos + length <= len(data), "truncated section")
        return data[pos : pos + length]

    names = section(strings)
    frames = []
    inspection = None
    for i in range(sections):
        (name,) = struct.unpack_from("<I", data, sh + section_size * i)
        if names.startswith(b".inspection\0", name):
            check(inspection is None, "duplicate inspection section")
            _, kind, flags, addr, pos, length = struct.unpack_from(
                "<6I", data, sh + section_size * i
            )
            check(
                pos >= code_end or pos + length <= code_start,
                "metadata overlaps loaded code",
            )
            check(
                (kind, flags, addr) == (1, 0, 0), "inspection section must be metadata"
            )
            inspection = section(i)
            check(len(inspection) == 204, "invalid inspection size")
            words = struct.unpack("<51I", inspection)
            check(words[:2] == (regions[2][1], entry), "invalid reset vectors")
            targets = (entry, words[2], *words[48:])
            check(len(set(targets)) == 5, "aliased inspection targets")
            for target in targets:
                check(
                    target & 1
                    and regions[0][0] <= target - 1 < regions[0][0] + sizes[0],
                    "invalid code target",
                )
            for slot in range(2, 48):
                reserved = 4 <= slot <= 10 or slot in (12, 13)
                check(
                    words[slot] == (0 if reserved else words[2]),
                    f"invalid vector {slot}",
                )
        if not names.startswith(b".stack_sizes\0", name):
            continue
        table = iter(section(i))
        for _ in table:
            for _ in range(3):
                next(table)
            length = 0
            for shift in range(0, 35, 7):
                byte = next(table)
                length |= (byte & 127) << shift
                if byte < 128:
                    break
            else:
                raise ValueError("invalid stack size")
            frames.append(length)
    check(frames and sum(frames) < sizes[2], "missing or excessive stack records")
    print(
        f"{sizes[0]} bytes code, {sizes[1]} bytes BSS, {sizes[2]} bytes reserved stack"
    )
    print(
        f"{len(frames)} stack records, {max(frames)} bytes largest, {sum(frames)} bytes combined"
    )
    return inspection, sizes[0]


def inspect(data):
    inspection, _ = _measure(data)
    check(inspection is not None, "missing inspection section")
    return inspection


def budget(data, limit):
    inspection, code = _measure(data)
    check(inspection is None, "unexpected packaging metadata in budget build")
    package = (4096 + 512 + code + 255) // 256 * 256
    print(f"{package} bytes with headers and padding, {(package + 4095) // 4096} pages")
    check(package <= limit, "exceeds rehearsed package size")


if __name__ == "__main__":
    if sys.argv[1] == "--budget":
        budget(Path(sys.argv[2]).read_bytes(), int(sys.argv[3]))
    else:
        inspect(Path(sys.argv[1]).read_bytes())
