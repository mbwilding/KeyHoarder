"""Select release downloads independently of the complete website catalogue."""

import json
import os
import shutil
import subprocess
from pathlib import Path


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def dependencies(metadata, name):
    packages = {Path(p["manifest_path"]).parent: p for p in metadata["packages"]}
    pending = [path for path, p in packages.items() if p["name"] == name]
    if not pending:
        raise ValueError(f"Missing workspace package {name}")
    result = set()
    while pending:
        path = pending.pop()
        if path in result:
            continue
        result.add(path)
        for dep in packages[path]["dependencies"]:
            if dep["kind"] != "dev" and dep.get("path"):
                pending.append(Path(dep["path"]))
    return result


def check_dependencies(metadata):
    generic = {
        "keyboards",
        "keyboard-manifest",
        "keyboard-links",
        "keyboard-bluetooth",
        "keyboard-settings",
        "keyboard-engine",
        "keyboard-lighting",
        "usb-composite",
        "hid-reports",
        "split-matrix",
        "settings-store",
        "config-protocol",
        "config-client",
        "firmware-bundle",
        "firmware-manifest",
        "stm32f303",
    }
    for package in generic:
        for path in dependencies(metadata, package):
            if path.name.startswith(("dygma-", "defy-", "neuron-")):
                raise ValueError(f"{package} depends on hardware adapter {path.name}")


def desktop_changed(changes, roots):
    for file in changes:
        if file in {
            "Cargo.lock",
            "Cargo.toml",
            ".cargo/config.toml",
            "COPYING",
            "docs/linux.md",
            "apps/configurator/assets/icons/README.md",
        }:
            return True
        if file.endswith(".md") or file.startswith(
            (
                "apps/configurator/assets/web/",
                "apps/configurator/xtask/",
                "apps/configurator/examples/",
                "apps/configurator/src/tests",
                "apps/configurator/tests/",
            )
        ):
            continue
        if file.startswith(
            (
                "packaging/desktop.py",
                "packaging/linux/",
                "keyboards/",
                "fixtures/",
                *roots,
            )
        ):
            return True
    return False


def downloads(manifest, published):
    previous = (
        {i["name"]: i["sha256"] for i in published["images"]} if published else {}
    )
    return [
        image["name"]
        for image in manifest["images"]
        if previous.get(image["name"]) != image["sha256"]
    ]


def main():
    workspace = json.loads(
        command("cargo", "metadata", "--no-deps", "--locked", "--format-version=1")
    )
    check_dependencies(workspace)
    roots = tuple(
        str(p.relative_to(workspace["workspace_root"])) + "/"
        for p in dependencies(workspace, "configurator")
    )
    source = Path("target/web-firmware")
    manifest = json.loads((source / "manifest.json").read_text())
    tag = "v" + manifest["version"]
    releases = json.loads(
        command(
            "gh",
            "release",
            "list",
            "--exclude-drafts",
            "--limit",
            "2",
            "--json",
            "tagName",
        )
    )
    previous = next((r["tagName"] for r in releases if r["tagName"] != tag), None)
    desktop = previous is None or desktop_changed(
        command("git", "diff", "--name-only", previous, "HEAD", "--").splitlines(),
        roots,
    )
    published = None
    if previous:
        contents = command(
            "git", "for-each-ref", "--format=%(contents)", f"refs/tags/{previous}"
        )
        published = json.loads(contents)
        if "v" + published["version"] != previous:
            raise ValueError("The previous release and its tagged catalogue disagree")
    images = downloads(manifest, published)
    output = Path("target/downloads")
    if output.exists():
        shutil.rmtree(output)
    output.mkdir()
    for name in ["manifest.json", *images]:
        shutil.copyfile(source / name, output / name)
    print(f"Desktop {desktop}, firmware downloads {images}")
    with open(os.environ["GITHUB_OUTPUT"], "a") as outputs:
        print(f"desktop={str(desktop).lower()}", file=outputs)
        print(f"publish={str(desktop or bool(images)).lower()}", file=outputs)


if __name__ == "__main__":
    main()
