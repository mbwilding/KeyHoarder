"""Size the recovery catalogue in an isolated copy of the Neuron build."""

import hashlib
import os
import struct
import subprocess
import sys
from pathlib import Path

from check import budget, check


def digest(data):
    return hashlib.sha256(data).digest()


def candidate(feature, limit):
    target = "thumbv6m-none-eabi"
    subprocess.run(
        [
            "cargo",
            "build",
            "--offline",
            "--locked",
            "--release",
            "-Zbuild-std=core",
            "-p",
            "defy-half",
            "--features",
            feature,
            "--bin",
            "half-budget",
            "--target",
            target,
        ],
        env=dict(os.environ, RUSTC_BOOTSTRAP="1", RUSTFLAGS="-Zemit-stack-sizes"),
        check=True,
    )
    elf = (
        Path(os.getenv("CARGO_TARGET_DIR", "target")) / target / "release/half-budget"
    ).read_bytes()
    budget(elf, limit)
    ph = struct.unpack_from("<I", elf, 28)[0]
    _, offset, _, _, length = struct.unpack_from("<5I", elf, ph)
    # Missing seal and reset vectors keep this measurement fixture unbootable.
    body = bytes(4608) + elf[offset : offset + length]
    return body + bytes(-len(body) % 256)


def approval(package, before, after, restore, expected, identity):
    pages = [list(digest(package[i : i + 4096])) for i in range(0, len(package), 4096)]
    check(4 < len(pages) <= 10, "unexpected recovery span")
    expected.extend(bytes(page) for page in pages)
    pages.extend([[0] * 32] * (10 - len(pages)))
    body = digest(package[256:] + b"\xff" * (-len(package) % 4096))
    expected.extend([body, before, after, identity])
    return (
        f"Approval {{ plan: Plan {{ pages: {pages}, length: {len(package)}, body: {list(body)} }},"
        f" package: {list(identity)}, before: {list(before)}, after: {list(after)}, restore: {str(restore).lower()} }}"
    )


def monitored(work, feature):
    from check import inspect
    from package import build

    check(
        work.name == "clock-build"
        and work.parent.name == "scanner-budget"
        and (work / "hal/src/trial_clock.rs").is_file(),
        "expected scratch build",
    )
    layout = work / "firmware/dygma/defy/rp2040/layout"
    source = (layout / "main.rs").read_text()
    start = source.index('unsafe extern "C" fn run(')
    end = source.index("\n}", start) + 2
    entry = Path(__file__).with_name("monitor.rs").read_text()
    source = (
        source[:start]
        + entry[entry.index('unsafe extern "C" fn run(') :]
        + source[end:]
    )
    (layout / "main.rs").write_text(source)
    target = "thumbv6m-none-eabi"
    env = dict(os.environ, RUSTC_BOOTSTRAP="1", RUSTFLAGS="-Zemit-stack-sizes")
    if feature in ("rf-budget", "mixed-budget"):
        env["CARGO_PROFILE_RELEASE_OPT_LEVEL"] = "z"
    subprocess.run(
        [
            "cargo",
            "build",
            "--offline",
            "--locked",
            "--release",
            "-Zbuild-std=core",
            "--manifest-path",
            str(work / "Cargo.toml"),
            "--target-dir",
            str(work / "target"),
            "-p",
            "defy-half",
            "--features",
            f"layout,{feature}",
            "--bin",
            "half-layout",
            "--target",
            target,
        ],
        env=env,
        check=True,
    )
    elf = (work / "target" / target / "release/half-layout").read_bytes()
    image = build(elf, inspect(elf), 255, 255)
    pages = 6 if feature == "shared-spi" else 10
    check(
        (pages - 1) * 4096 < len(image) <= pages * 4096,
        f"unexpected {feature} size: {len(image)}",
    )
    (work / f"scanner.{feature}.elf").write_bytes(elf)
    print(f"Sealed {feature} {len(image)} bytes, SHA256 {digest(image).hex()}")
    return image


def catalogue(work, monitor):
    stock = Path(
        "official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin"
    ).read_bytes()
    stock += b"\xff" * 256
    check(
        digest(stock).hex()
        == "796d136dc419791bd83b4aa54e11ad1101192f52362924cd5fd2434bd0ee731e",
        "unexpected stock scanner",
    )
    wired = bytes.fromhex(
        "d1a809f05793115d05f4e3dc096f63564ddd6b65dac72efa1452bf2c3de3f1da"
    )
    (work / "scanner.stock").write_bytes(stock)
    entries = []
    expected = []
    for feature, limit in [("shared-spi", 23808), ("rf-budget", 40960)]:
        package = monitored(work, feature) if monitor else candidate(feature, limit)
        (work / f"scanner.{feature}").write_bytes(package)
        span = (len(package) + 4095) // 4096 * 4096
        suffix = stock[span:]
        installed = package.ljust(span, b"\xff") + suffix
        entries.append(
            approval(
                package, wired, digest(installed), False, expected, digest(package)
            )
        )
        entries.append(
            approval(
                stock[:span],
                digest(suffix),
                digest(stock),
                True,
                expected,
                digest(package),
            )
        )
    if monitor:
        (work / "scanner.mixed-budget").write_bytes(monitored(work, "mixed-budget"))
    (work / "catalogue.sha256").write_bytes(b"".join(expected))
    return "\npub static BUDGET: [Approval; 4] = [" + ",\n".join(entries) + "];\n"


def replace(path, old, new):
    text = path.read_text()
    check(text.count(old) == 1, f"unexpected source in {path}")
    path.write_text(text.replace(old, new))


def prepare(work, monitor):
    check(
        work.name == "clock-build"
        and work.parent.name == "scanner-budget"
        and (work / "hal/src/trial_clock.rs").is_file(),
        "expected scratch build",
    )
    loader = work / "crates/defy-half-loader/src"
    neuron = work / "firmware/dygma/defy/neuron-wireless/src"
    table = catalogue(work, monitor)
    replace(
        loader / "lib.rs",
        '#[cfg(all(feature = "rescue", not(target_os = "none")))]',
        '#[cfg(feature = "rescue")]',
    )
    replace(loader / "paged.rs", "pub struct Plan {", table + "pub struct Plan {")
    plan = loader / "paged.rs"
    replace(plan, "if bytes.len() > backup::SIZE {", "if bytes.len() > MAX_SPAN {")
    plan.write_text(plan.read_text().replace("backup::SIZE / PAGE", "MAX_SPAN / PAGE"))
    replace(
        neuron / "recovery.rs",
        '#[cfg(not(target_os = "none"))]\npub mod paged;',
        "pub mod paged;",
    )
    replace(
        neuron / "main.rs",
        "    let mut config = Config::default();",
        """    if core::hint::black_box(true) { loop { core::hint::spin_loop(); } }
    let mut config = Config::default();""",
    )
    replace(
        neuron / "recovery.rs",
        "    let name = match target {",
        """
    if let Recovery::Half(side) = target
        && core::hint::black_box(false)
    {
        return paged::run(buffers, driver, lines, bus, side, &defy_half_loader::paged::BUDGET, delay).await;
    }
    let name = match target {""",
    )


if __name__ == "__main__":
    prepare(Path(sys.argv[1]).resolve(), sys.argv[2:] == ["--monitor"])
