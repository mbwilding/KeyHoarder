"""Check or install the Moonlander revision A image with dfu-util 0.11."""

import argparse
import hashlib
from pathlib import Path
import re
import struct
import subprocess
import tempfile

BASE = 0x08000000
LIMIT = 0x1C000
FLASH = 256 * 1024
PAGE = 2048


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def check_image(image):
    require(392 < len(image) <= LIMIT, "Invalid Moonlander application size")
    stack, reset = struct.unpack_from("<II", image)
    require(stack == 0x20008000 and reset == BASE + 393,
            "Unexpected Moonlander stack or reset vector")
    require(b"ZSA Moonlander" in image and b"ZSA Technology Labs" in image,
            "Missing Moonlander identity")


def loader():
    command = ["dfu-util", "-d", ",0483:df11"]
    listing = subprocess.check_output(command + ["-l"], text=True)
    devices = [line for line in listing.splitlines() if line.startswith("Found DFU:")]
    flash = [line for line in devices if "alt=0," in line]
    require(len(flash) == 1 and re.search(
        r'name="@Internal Flash\s+/0x08000000/128\*0002Kg"', flash[0]),
        "Expected one STM32 DFU loader with 128 pages of 2 KiB")
    match = re.search(r'path="([^"]+)".*serial="([^"]+)"', flash[0])
    require(match, "Cannot identify the loader")
    return command + ["-p", match[1], "-S", "," + match[2], "-a", "0"]


def read(command, path):
    subprocess.run(command + ["-s", f"{BASE:#x}:{FLASH}", "-U", str(path)], check=True)
    data = path.read_bytes()
    require(len(data) == FLASH, "Incomplete flash read")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("backup", type=Path)
    parser.add_argument("--image", type=Path, default=Path("target/moonlander.bin"))
    parser.add_argument("--install", metavar="SHA256", help="write this exact image after checks")
    args = parser.parse_args()
    image = args.image.read_bytes()
    check_image(image)
    digest = hashlib.sha256(image).hexdigest()
    if args.install:
        require(args.install == digest, "Image checksum mismatch")
    backup = args.backup.read_bytes()
    require(len(backup) == FLASH, "Expected a full 256 KiB backup")
    if "Moonlander Mark I".encode("utf-16le") in backup:
        require(bytes.fromhex("97326919") in backup, "Expected revision A USB identity")
    else:
        check_image(backup[:LIMIT])
    command = loader()
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        require(read(command, folder / "before.bin") == backup,
                "Device contents differ from the supplied backup")
        print(f"Verified backup and {len(image)} byte image {digest}", flush=True)
        if not args.install:
            return
        end = (len(image) + PAGE - 1) // PAGE * PAGE
        padded = image.ljust(end, b"\xff")
        staged = folder / "application.bin"
        staged.write_bytes(padded)
        subprocess.run(command + ["-s", hex(BASE), "-D", str(staged)], check=True)
        require(read(command, folder / "after.bin") == padded + backup[end:],
                "Flash verification failed. Staying in DFU.")
        subprocess.run(command + ["-s", f"{BASE:#x}:leave"], check=True)


if __name__ == "__main__":
    main()
