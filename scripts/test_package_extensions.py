#!/usr/bin/env python3
"""Extension manifests keep their security boundary and archives stay deterministic."""

import copy
import json
from pathlib import Path
import shutil
import tempfile
import unittest
import zipfile

import package_extensions as packaging

ROOT = Path(__file__).resolve().parents[1]


def load(relative):
    return json.loads((ROOT / "extensions" / relative).read_text(encoding="utf-8"))


class Manifests(unittest.TestCase):
    def setUp(self):
        self.version = packaging.cargo_version(ROOT)
        self.chromium = load("browser/manifest.chromium.json")
        self.firefox = load("browser/manifest.firefox.json")
        self.vscode = load("vscode/package.json")

    def test_repository_manifests_pass(self):
        packaging.check_browser(self.chromium, self.version, firefox=False)
        packaging.check_browser(self.firefox, self.version, firefox=True)
        packaging.check_vscode(self.vscode, self.version)

    def rejects_browser(self, change, message, firefox=False):
        manifest = copy.deepcopy(self.firefox if firefox else self.chromium)
        change(manifest)
        with self.assertRaisesRegex(ValueError, message):
            packaging.check_browser(manifest, self.version, firefox=firefox)

    def test_browser_boundary_violations_are_rejected(self):
        self.rejects_browser(lambda m: m.update(host_permissions=["<all_urls>"]), "keys must be exactly")
        self.rejects_browser(lambda m: m.update(background={"service_worker": "x.js"}), "keys must be exactly")
        self.rejects_browser(lambda m: m.update(manifest_version=2), "Manifest V3")
        self.rejects_browser(lambda m: m.update(version="0.0.1"), "version must be")
        self.rejects_browser(lambda m: m.update(permissions=["storage", "tabs"]), r"exactly \[storage\]")
        self.rejects_browser(lambda m: m["content_scripts"][0]["matches"].append("https://*/*"), "loopback")
        self.rejects_browser(lambda m: m["content_scripts"][0].update(all_frames=True), "loopback")
        self.rejects_browser(lambda m: m["content_scripts"][0]["js"].append("extra.js"), "loopback")
        self.rejects_browser(lambda m: m.update(options_ui={"page": "x.html"}), "options page")
        self.rejects_browser(lambda m: m.pop("browser_specific_settings"), "keys must be exactly", firefox=True)
        self.rejects_browser(lambda m: m["browser_specific_settings"].update(safari={}), "only gecko", firefox=True)
        self.rejects_browser(lambda m: m["browser_specific_settings"]["gecko"].update(id="x@y"), "extension ID", firefox=True)
        self.rejects_browser(
            lambda m: m["browser_specific_settings"]["gecko"].pop("data_collection_permissions"), "no data collection", firefox=True
        )

    def rejects_vscode(self, change, message):
        manifest = copy.deepcopy(self.vscode)
        change(manifest)
        with self.assertRaisesRegex(ValueError, message):
            packaging.check_vscode(manifest, self.version)

    def test_vscode_boundary_violations_are_rejected(self):
        self.rejects_vscode(lambda m: m.update(version="0.0.1"), "version must be")
        self.rejects_vscode(lambda m: m.update(publisher="other"), "critx.regen-ssg")
        self.rejects_vscode(lambda m: m.update(main="./other.js"), "entry point")
        self.rejects_vscode(lambda m: m.update(dependencies={"left-pad": "1"}), "dependencies")
        self.rejects_vscode(lambda m: m.update(devDependencies={"typescript": "5"}), "devDependencies")
        self.rejects_vscode(lambda m: m.update(scripts={"postinstall": "x"}), "scripts")
        self.rejects_vscode(lambda m: m["capabilities"]["untrustedWorkspaces"].update(supported=True), "untrusted")
        self.rejects_vscode(lambda m: m["capabilities"].pop("untrustedWorkspaces"), "untrusted")
        for setting in ("regen.executable", "regen.caddyExecutable"):
            self.rejects_vscode(
                lambda m, s=setting: m["contributes"]["configuration"]["properties"][s].update(scope="window"), "machine scoped"
            )


class Sources(unittest.TestCase):
    def check(self, files, allowed):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            for name, text in files.items():
                (directory / name).parent.mkdir(parents=True, exist_ok=True)
                (directory / name).write_text(text, encoding="utf-8")
            packaging.check_sources(directory, allowed)

    def test_only_builtin_vscode_and_relative_requires_are_allowed(self):
        self.check({"a.js": 'require("node:fs"); require("./lib/b.js"); require("vscode");', "test/t.js": 'require("chai")'}, {"vscode"})
        with self.assertRaisesRegex(ValueError, "requires lodash"):
            self.check({"a.js": "require('lodash')"}, {"vscode"})
        with self.assertRaisesRegex(ValueError, "requires vscode"):
            self.check({"a.js": 'require("vscode")'}, set())
        with self.assertRaisesRegex(ValueError, "ES module imports"):
            self.check({"a.js": 'import x from "y";'}, set())


class Archives(unittest.TestCase):
    def test_archives_are_complete_and_byte_reproducible(self):
        with tempfile.TemporaryDirectory() as temporary:
            first = packaging.package(Path(temporary) / "a")
            second = packaging.package(Path(temporary) / "b")
            self.assertEqual([path.name for path in first], [path.name for path in second])
            for left, right in zip(first, second):
                self.assertEqual(left.read_bytes(), right.read_bytes(), left.name)
            names = {path.name: set(zipfile.ZipFile(path).namelist()) for path in first}
            version = packaging.cargo_version(ROOT)
            self.assertEqual(set(names), set(packaging.archive_names(version)))
            browser = {"manifest.json", "resolve.js", "content.js", "options.html", "options.js", "LICENSE"}
            self.assertEqual(names[f"regen-dev-inspector-chromium-{version}.zip"], browser)
            self.assertEqual(names[f"regen-dev-inspector-firefox-{version}.zip"], browser)
            vsix = names[f"regen-ssg-{version}.vsix"]
            self.assertIn("[Content_Types].xml", vsix)
            self.assertIn("extension/lib/open.js", vsix)
            self.assertIn("extension/lib/language.js", vsix)
            self.assertFalse(any("/test/" in name for name in vsix))
            with zipfile.ZipFile(first[-1]) as archive:
                self.assertIn(f'Version="{version}" Publisher="critx"', archive.read("extension.vsixmanifest").decode())

    def test_generated_source_files_stay_out_of_archives(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "repo"
            shutil.copytree(ROOT / "extensions", root / "extensions")
            shutil.copy(ROOT / "Cargo.toml", root / "Cargo.toml")
            shutil.copy(ROOT / "LICENSE", root / "LICENSE")
            (root / "extensions" / "browser" / "generated.js").write_text("const privateBuild = true;\n", encoding="utf-8")
            archives = packaging.package(root / "out", root)
            members = set()
            for path in archives:
                with zipfile.ZipFile(path) as archive:
                    members.update(archive.namelist())
            self.assertNotIn("generated.js", members)

    def test_invalid_manifests_write_nothing(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "repo"
            shutil.copytree(ROOT / "extensions", root / "extensions", ignore=shutil.ignore_patterns("test"))
            shutil.copy(ROOT / "Cargo.toml", root / "Cargo.toml")
            shutil.copy(ROOT / "LICENSE", root / "LICENSE")
            manifest = root / "extensions" / "browser" / "manifest.firefox.json"
            data = json.loads(manifest.read_text(encoding="utf-8"))
            data["permissions"].append("tabs")
            manifest.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "storage"):
                packaging.package(root / "out", root)
            self.assertFalse((root / "out").exists())


if __name__ == "__main__":
    unittest.main()
