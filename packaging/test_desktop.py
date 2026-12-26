import os
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

import desktop


class Desktop(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.target = Path(temp.name)
        self.build = self.target / "release"
        self.build.mkdir()
        self.enterContext(patch.object(desktop, "TARGET", self.target))
        self.enterContext(
            patch.object(desktop.platform, "machine", return_value="AMD64")
        )

    def test_release_version_uses_the_run_number_and_rejects_paths(self):
        with patch.dict(os.environ, {"GITHUB_RUN_NUMBER": "123"}):
            self.assertTrue(desktop.release_version(None).endswith(".123"))
            self.assertEqual(desktop.release_version("2.3.4"), "2.3.4")
        with self.assertRaises(ValueError):
            desktop.release_version("../other")

    def test_linux_includes_the_udev_rule_at_the_documented_path(self):
        binary = self.build / "configurator"
        binary.write_bytes(b"linux binary")
        binary.chmod(0o755)
        with patch.object(desktop.sys, "platform", "linux"):
            archive = desktop.package("2.3.4")
        self.assertEqual(archive.name, "KeyHoarder-2.3.4-linux-x86_64.tar.gz")
        with tarfile.open(archive) as package:
            executable = package.getmember("KeyHoarder/KeyHoarder")
            self.assertTrue(executable.mode & 0o111)
            self.assertEqual(
                package.extractfile(executable).read(), binary.read_bytes()
            )
            rule = "packaging/linux/70-keyhoarder.rules"
            self.assertIn("KeyHoarder/" + rule, package.getnames())
            self.assertIn(
                rule.encode(), package.extractfile("KeyHoarder/docs/linux.md").read()
            )

    @patch("desktop.subprocess.check_output")
    def test_windows_includes_executable_and_licences(self, output):
        output.return_value = "  Name: KERNEL32.dll\n  Name: HID.DLL\n"
        (self.build / "configurator.exe").write_bytes(b"windows binary")
        with patch.object(desktop.sys, "platform", "win32"):
            archive = desktop.package("2.3.4")
        output.assert_called_once_with(
            ["llvm-readobj", "--coff-imports", self.build / "configurator.exe"],
            text=True,
        )
        self.assertEqual(archive.name, "KeyHoarder-2.3.4-windows-x86_64.zip")
        with zipfile.ZipFile(archive) as package:
            self.assertEqual(
                package.read("KeyHoarder/KeyHoarder.exe"), b"windows binary"
            )
            for name in ("COPYING", "OFL.txt", "icons.md"):
                self.assertTrue(package.read("KeyHoarder/" + name))

    @patch("desktop.subprocess.check_output")
    def test_windows_rejects_dynamic_runtime_or_unrecognised_imports(self, output):
        for name in (
            "VCRUNTIME140.dll",
            "VCRUNTIME140_1.dll",
            "msvcp140.dll",
            "api-ms-win-crt-string-l1-1-0.dll",
            "ucrtbase.dll",
        ):
            output.return_value = f"  Name: kernel32.dll\n  Name: {name}\n"
            with self.assertRaisesRegex(ValueError, "static Visual C"):
                desktop.check_windows_runtime("app.exe")
        output.return_value = ""
        with self.assertRaisesRegex(ValueError, "verify Windows"):
            desktop.check_windows_runtime("app.exe")
