"""Size the recovery catalogue in an isolated copy of the Neuron build."""

import hashlib
import os
import struct
import subprocess
import sys
from pathlib import Path

from check import budget, check


DOCK = "dock-budget,mixed-budget"


def digest(data):
    return hashlib.sha256(data).digest()


def build_env(feature):
    env = dict(os.environ, RUSTC_BOOTSTRAP="1", RUSTFLAGS="-Zemit-stack-sizes")
    if feature in ("rf-budget", "mixed-budget", DOCK):
        env["CARGO_PROFILE_RELEASE_OPT_LEVEL"] = "z"
    return env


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
        env=build_env(feature),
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


def approval(package, before, after, operation, expected, identity, capacity=10):
    pages = [list(digest(package[i : i + 4096])) for i in range(0, len(package), 4096)]
    check(4 < len(pages) <= capacity, "unexpected recovery span")
    expected.extend(bytes(page) for page in pages)
    pages.extend([[0] * 32] * (capacity - len(pages)))
    body = digest(package[256:] + b"\xff" * (-len(package) % 4096))
    expected.extend([body, before, after, identity])
    return (
        f"Approval {{ plan: Plan {{ pages: {pages}, length: {len(package)}, body: {list(body)} }},"
        f" package: {list(identity)}, before: {list(before)}, after: {list(after)}, operation: Operation::{operation} }}"
    )


def monitored(work, feature):
    from check import inspect
    from package import build

    check(
        work.name == "clock-build"
        and work.parent.name in (("dock-check", "dock-recovery-check", "dock-config-check", "dock-battery-check") if feature == DOCK else ("scanner-budget",))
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
        env=build_env(feature),
        check=True,
    )
    elf = (work / "target" / target / "release/half-layout").read_bytes()
    image = build(elf, inspect(elf), 255, 255)
    pages = {DOCK: 13, "shared-spi": 6}.get(feature,10)
    check(
        (pages - 1) * 4096 < len(image) <= pages * 4096,
        f"unexpected {feature} size: {len(image)}",
    )
    name = "dock" if feature == DOCK else feature
    (work / f"scanner.{name}.elf").write_bytes(elf)
    print(f"Sealed {feature} {len(image)} bytes, SHA256 {digest(image).hex()}")
    return image


def catalogue(work, monitor, packages=None, dock=False):
    capacity = 13 if dock else 10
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
    if packages is not None:
        check((packages / "scanner.stock").read_bytes() == stock, "unexpected stock reference")
    (work / "scanner.stock").write_bytes(stock)
    returns = []
    return_digests = []
    if monitor:
        prefix = Path("target/half/defy-bright-lab.bin").read_bytes()
        prefix = prefix.ljust(16384, b"\xff")
        if packages is not None:
            check((packages / "scanner.wired").read_bytes() == prefix, "unexpected wired reference")
            (work / "scanner.wired").write_bytes(prefix)
        saved = prefix + stock[16384:]
        check(digest(saved) == wired, "unexpected wired image")
        (work / "scanner.return").write_bytes(saved[:capacity * 4096])
    entries = []
    expected = []
    if monitor and packages is None and not dock:
        (work / "scanner.rf-budget").write_bytes(monitored(work, "rf-budget"))
    radio = "dock" if dock else "mixed-budget" if monitor else "rf-budget"
    for feature, limit in [("shared-spi", 24320), (radio, 40960)]:
        if dock and packages is None:
            if feature == radio:
                package = (work.parents[1] / "dock-recovery-check/clock-build/scanner.dock").read_bytes()
                check(12 * 4096 < len(package) <= 13 * 4096, "expected thirteen dock pages")
            else:
                package = (work.parents[1] / "scanner-budget/clock-build/scanner.shared-spi").read_bytes()
        elif packages is None:
            package = monitored(work, feature) if monitor else candidate(feature, limit)
        else:
            package = (packages / f"scanner.{feature}").read_bytes()
            pins = {
                "shared-spi": "fbb77fd7bea7a5a9599002f52ef4e781db6f1c7d56d16670cc1eccad4d144960",
                "dock": "d76649c217f108b32076121ef9b7402f784027f46b36e7d1590bb94de9d12772",
                "mixed-budget": "d20d0665c16385668fda25c6de1f82ff4b740fbfa737c929040f3490876a97ff",
            }
            check(digest(package).hex() == pins[feature], f"unexpected {feature} package")
        (work / f"scanner.{feature}").write_bytes(package)
        span = (len(package) + 4095) // 4096 * 4096
        suffix = stock[span:]
        installed = package.ljust(span, b"\xff") + suffix
        entries.append(
            approval(
                package,
                digest(stock) if feature == "dock" else wired,
                digest(installed),
                "Install",
                expected,
                digest(package),
                capacity,
            )
        )
        entries.append(
            approval(
                stock[:span],
                digest(suffix),
                digest(stock),
                "Stock",
                expected,
                digest(package), capacity,
            )
        )
        if monitor:
            returns.append(
                approval(saved[:span], digest(suffix), wired, "Wired", return_digests, digest(package), capacity)
            )
    entries.extend(returns)
    expected.extend(return_digests)
    (work / "catalogue.sha256").write_bytes(b"".join(expected))
    return f"\npub static BUDGET: [Approval; {len(entries)}] = [" + ",\n".join(entries) + "];\n"


def replace(path, old, new):
    text = path.read_text()
    check(text.count(old) == 1, f"unexpected source in {path}")
    path.write_text(text.replace(old, new))


def prepare(work, monitor, packages=None, dock=False):
    check(
        work.name == "clock-build"
        and work.parent.name == ("dock-catalogue" if dock else "trial" if packages else "scanner-budget")
        and (work / "hal/src/trial_clock.rs").is_file(),
        "expected scratch build",
    )
    loader = work / "crates/defy-half-loader/src"
    neuron = work / "firmware/dygma/defy/neuron-wireless/src"
    if packages is not None:
        dock = (packages / "scanner.dock").exists()
        check(dock != (packages / "scanner.mixed-budget").exists(), "expected one radio package")
    table = catalogue(work, monitor, packages, dock)
    if packages is not None:
        check((packages / "catalogue.sha256").read_bytes() == (work / "catalogue.sha256").read_bytes(),
              "scanner catalogue differs from rehearsal")
    if dock:
        table = '#[cfg(target_os = "none")]' + table
        replace(loader / "paged.rs", "const MAX_SPAN: usize = 10 * PAGE;", "const MAX_SPAN: usize = 13 * PAGE;")

    replace(loader / "paged.rs", "pub struct Plan {", table + "pub struct Plan {")
    if packages is not None:
        replace(
            neuron / "recovery.rs",
            "    let name = match target {",
            """    if target == Recovery::Update { return; }
    if let Recovery::Half(side) = target {
        return paged::run(buffers, driver, lines, bus, side, &defy_half_loader::paged::BUDGET, delay).await;
    }
    let name = match target {""",
        )
        return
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
    if sys.argv[2:] == ["--dock"]:
        work = Path(sys.argv[1]).resolve()
        image = monitored(work, DOCK)
        (work / "scanner.dock").write_bytes(image)
    elif sys.argv[2:] == ["--dock-catalogue"]:
        prepare(Path(sys.argv[1]).resolve(), True, dock=True)
    elif len(sys.argv) == 4 and sys.argv[2] == "--paged-trial":
        prepare(Path(sys.argv[1]).resolve(), True, Path(sys.argv[3]))
    else:
        prepare(Path(sys.argv[1]).resolve(), sys.argv[2:] == ["--monitor"])
