import copy
import unittest

from release import dependencies, desktop_changed, downloads


class Release(unittest.TestCase):
    def test_transitive_dependencies_exclude_dev_tools(self):
        def package(name, deps):
            return {
                "name": name,
                "manifest_path": name + "/Cargo.toml",
                "dependencies": deps,
            }

        workspace = {
            "packages": [
                package(
                    "app",
                    [
                        {"kind": None, "path": "client"},
                        {"kind": "dev", "path": "tests"},
                    ],
                ),
                package("client", [{"kind": "build", "path": "protocol"}]),
                package("protocol", []),
            ]
        }
        self.assertEqual(
            {p.name for p in dependencies(workspace, "app")},
            {"app", "client", "protocol"},
        )

    def test_hardware_and_web_only_changes(self):
        roots = ("apps/configurator/", "crates/config-client/")
        for path in (
            "apps/configurator/assets/web/index.html",
            "firmware/stm32f303/src/main.rs",
            "docs/images/defy.png",
            "apps/configurator/tests/web.cjs",
            "packaging/test_desktop.py",
            "packaging/release.py",
        ):
            self.assertFalse(desktop_changed([path], roots))
        for path in (
            "apps/configurator/src/lib.rs",
            "crates/config-client/src/lib.rs",
            "keyboards/zsa/voyager/keyboard.toml",
            "packaging/desktop.py",
        ):
            self.assertTrue(desktop_changed([path], roots))

    def test_neuron_change_does_not_reissue_scanner_or_other_boards(self):
        published = {
            "version": "0.1.38",
            "images": [
                {"name": "neuron.bin", "version": "0.1.38", "sha256": "before"},
                {"name": "halves.bin", "version": "0.1.36", "sha256": "scanner"},
                {"name": "voyager.bin", "version": "0.1.38", "sha256": "board"},
            ],
        }
        manifest = copy.deepcopy(published)
        manifest["version"] = "0.1.40"
        manifest["images"][0].update(sha256="after", version="0.1.40")
        self.assertEqual(downloads(manifest, published), ["neuron.bin"])
        self.assertEqual(len(downloads(manifest, None)), 3)
        next_build = copy.deepcopy(manifest)
        next_build["version"] = "0.1.41"
        self.assertEqual(downloads(next_build, manifest), [])
        self.assertEqual(downloads(next_build, published), ["neuron.bin"])
