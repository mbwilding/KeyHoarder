"""Package desktop release binaries built by Cargo on the current platform."""

import argparse
import os
import platform
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
ASSETS = ROOT / "apps/configurator/assets"
NAME = "KeyHoarder"


def release_version(version):
    if version is None:
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        base = workspace["workspace"]["package"]["version"].rsplit(".", 1)[0]
        version = f"{base}.{os.environ.get('GITHUB_RUN_NUMBER', '')}"
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError(
            "Supply a release version such as 0.1.42 or set GITHUB_RUN_NUMBER"
        )
    return version


def licences(folder):
    folder.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(ROOT / "COPYING", folder / "COPYING")
    shutil.copyfile(ASSETS / "fonts/OFL.txt", folder / "OFL.txt")
    shutil.copyfile(ASSETS / "icons/README.md", folder / "icons.md")


def check_windows_runtime(executable):
    imports = subprocess.check_output(
        ["llvm-readobj", "--coff-imports", executable], text=True
    )
    libraries = re.findall(r"^\s*name: (\S+\.dll)\s*$", imports.lower(), re.MULTILINE)
    if "kernel32.dll" not in libraries:
        raise ValueError("Could not verify Windows DLL imports")
    for name in libraries:
        if name.startswith(("vcruntime", "msvcp1", "ucrtbase", "api-ms-win-crt-")):
            raise ValueError(f"Expected the static Visual C++ runtime, found {name}")


def macos(work, output, version):
    app = work / f"{NAME}.app"
    contents = app / "Contents"
    executable = contents / "MacOS" / NAME
    executable.parent.mkdir(parents=True)
    resources = contents / "Resources"
    licences(resources)
    arm = TARGET / "aarch64-apple-darwin/release"
    intel = TARGET / "x86_64-apple-darwin/release"
    subprocess.run(
        [
            "lipo",
            "-create",
            arm / "configurator",
            intel / "configurator",
            "-output",
            executable,
        ],
        check=True,
    )
    subprocess.run(["lipo", executable, "-verify_arch", "arm64", "x86_64"], check=True)
    icons = (arm / "build").glob("configurator*/**/out/icon.png")
    png = max(icons, key=lambda path: path.stat().st_mtime_ns).read_bytes()
    chunk = b"ic08" + (len(png) + 8).to_bytes(4, "big") + png
    (resources / f"{NAME}.icns").write_bytes(
        b"icns" + (len(chunk) + 8).to_bytes(4, "big") + chunk
    )
    info = {
        "CFBundleName": NAME,
        "CFBundleIdentifier": "com.keyhoarder.configurator",
        "CFBundleExecutable": NAME,
        "CFBundleIconFile": f"{NAME}.icns",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "LSMinimumSystemVersion": os.environ.get("MACOSX_DEPLOYMENT_TARGET", "11.0"),
        "NSHighResolutionCapable": True,
        "NSBluetoothAlwaysUsageDescription": "Connect to a paired keyboard to read and edit its settings.",
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    subprocess.run(
        ["codesign", "--force", "--sign", "-", "--timestamp=none", app], check=True
    )
    subprocess.run(["codesign", "--verify", "--strict", app], check=True)
    archive = output / f"{NAME}-{version}-macos-universal.zip"
    subprocess.run(["ditto", "-c", "-k", "--keepParent", app, archive], check=True)
    return archive


def package(version):
    output = TARGET / "desktop"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        if sys.platform == "darwin":
            return macos(work, output, version)
        if platform.machine().lower() not in ("amd64", "x86_64"):
            raise ValueError("Windows and Linux packages require an x86_64 host")
        folder = work / NAME
        licences(folder)
        if sys.platform == "win32":
            platform_name, kind, suffix = "windows", "zip", ".exe"
            check_windows_runtime(TARGET / "release/configurator.exe")
        elif sys.platform == "linux":
            platform_name, kind, suffix = "linux", "gztar", ""
            rule = Path("packaging/linux/70-keyhoarder.rules")
            (folder / rule.parent).mkdir(parents=True)
            shutil.copyfile(ROOT / rule, folder / rule)
            (folder / "docs").mkdir()
            shutil.copyfile(ROOT / "docs/linux.md", folder / "docs/linux.md")
        else:
            raise ValueError(f"Unsupported desktop platform {sys.platform}")
        shutil.copy(
            TARGET / "release" / f"configurator{suffix}", folder / f"{NAME}{suffix}"
        )
        name = output / f"{NAME}-{version}-{platform_name}-x86_64"
        return Path(shutil.make_archive(str(name), kind, work, NAME))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", nargs="?")
    print(package(release_version(parser.parse_args().version)))
