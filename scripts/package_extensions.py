#!/usr/bin/env python3
"""Check the editor and browser extension manifests and write deterministic archives."""

import argparse
import json
from pathlib import Path
import re
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BROWSER_FILES = ("resolve.js", "content.js", "options.html", "options.js")
VSCODE_FILES = ("package.json", "extension.js", "lib/lifecycle.js", "lib/open.js", "lib/sites.js", "lib/language.js", "README.md")
CONTENT_SCRIPTS = [{
    "matches": ["http://127.0.0.1/*", "http://localhost/*"],
    "js": ["resolve.js", "content.js"],
    "run_at": "document_idle",
}]
BROWSER_KEYS = {"manifest_version", "name", "version", "description", "permissions", "content_scripts", "options_ui"}
REQUIRE = re.compile(r"""\brequire\(\s*["']([^"']+)["']\s*\)""")
ES_IMPORT = re.compile(r"""^\s*import[\s{*"']""", re.MULTILINE)
# Fixed timestamp keeps archive bytes independent of checkout and build time.
EPOCH = (1980, 1, 1, 0, 0, 0)


def cargo_version(root):
    return tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]


def read_source(path):
    require(path.is_file() and not path.is_symlink(), f"extension source must be a regular file: {path}")
    return path.read_bytes()


def archive_names(version):
    return sorted((
        f"regen-dev-inspector-chromium-{version}.zip",
        f"regen-dev-inspector-firefox-{version}.zip",
        f"regen-ssg-{version}.vsix",
    ))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_browser(manifest, version, firefox):
    """Closed checks: MV3, storage only, no host permissions, loopback-only content scripts."""
    expected = BROWSER_KEYS | ({"browser_specific_settings"} if firefox else set())
    require(set(manifest) == expected, f"browser manifest keys must be exactly {sorted(expected)}")
    require(manifest["manifest_version"] == 3, "browser manifest must use Manifest V3")
    require(manifest["version"] == version, f"browser manifest version must be {version}")
    require(manifest["permissions"] == ["storage"], "browser permissions must be exactly [storage]")
    require(manifest["content_scripts"] == CONTENT_SCRIPTS, "content scripts must match only loopback dev pages")
    require(manifest["options_ui"] == {"page": "options.html", "open_in_tab": False}, "unexpected options page")
    if firefox:
        gecko = manifest["browser_specific_settings"].get("gecko", {})
        require(set(manifest["browser_specific_settings"]) == {"gecko"}, "only gecko settings are allowed")
        require(gecko.get("id") == "regen-dev-inspector@critx.ai", "unexpected Firefox extension ID")
        require(gecko.get("data_collection_permissions") == {"required": ["none"]}, "Firefox must declare no data collection")


def check_vscode(manifest, version):
    """Closed checks: trusted workspaces only, machine-scoped executables, no dependencies."""
    require(manifest.get("version") == version, f"VS Code extension version must be {version}")
    require((manifest.get("publisher"), manifest.get("name")) == ("critx", "regen-ssg"), "URI handler identity must stay critx.regen-ssg")
    require(manifest.get("main") == "./extension.js", "unexpected VS Code entry point")
    for key in ("dependencies", "devDependencies", "optionalDependencies", "peerDependencies", "bundledDependencies", "scripts"):
        require(key not in manifest, f"VS Code extension must not declare {key}")
    activation_events = manifest.get("activationEvents", [])
    for command in ("regen.switchContentLanguage", "regen.compareContentLanguages", "regen.contentLanguageActions"):
        require(f"onCommand:{command}" in activation_events, f"{command} must activate explicitly")
    contributes = manifest.get("contributes", {})
    commands = contributes.get("commands", [])
    enablement = "editorLangId == yaml && regen.contentLanguageSwitchable"
    for command_id in ("regen.switchContentLanguage", "regen.compareContentLanguages", "regen.contentLanguageActions"):
        require(any(
            command.get("command") == command_id and command.get("enablement") == enablement
            for command in commands
        ), f"{command_id} must be restricted to local YAML content")
    editor_titles = contributes.get("menus", {}).get("editor/title", [])
    require(any(
        item.get("command") == "regen.switchContentLanguage" and
        item.get("when") == enablement
        for item in editor_titles
    ), "language switch action must be restricted to local YAML content")
    require(any(
        item.get("command") == "regen.compareContentLanguages" and
        item.get("when") == enablement
        for item in editor_titles
    ), "language compare action must be restricted to local YAML content")
    editor_context = contributes.get("menus", {}).get("editor/context", [])
    require(any(
        item.get("command") == "regen.compareContentLanguages" and
        item.get("when") == enablement
        for item in editor_context
    ), "language compare context action must be restricted to local YAML content")
    require("keybindings" not in contributes, "language actions must not add a default keybinding")
    capabilities = manifest.get("capabilities", {})
    require(capabilities.get("untrustedWorkspaces", {}).get("supported") is False, "untrusted workspaces must be unsupported")
    properties = manifest.get("contributes", {}).get("configuration", {}).get("properties", {})
    for setting in ("regen.executable", "regen.caddyExecutable"):
        require(properties.get(setting, {}).get("scope") == "machine", f"{setting} must be machine scoped")


def check_sources(directory, allowed):
    """Plain JavaScript only: no package imports beyond Node built-ins, vscode and relative files."""
    for path in sorted(directory.rglob("*.js")):
        if "test" in path.relative_to(directory).parts:
            continue
        require(path.is_file() and not path.is_symlink(), f"extension source must be a regular file: {path}")
        text = path.read_text(encoding="utf-8")
        for name in REQUIRE.findall(text):
            require(name.startswith(("./", "node:")) or name in allowed, f"{path.name} requires {name}")
        require(not ES_IMPORT.search(text), f"{path.name} uses ES module imports")


def read_json(path):
    return json.loads(read_source(path))


def write_zip(path, members):
    """members: archive name -> text bytes; sorted names, fixed metadata, LF line ends."""
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name in sorted(members):
            info = zipfile.ZipInfo(name, EPOCH)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            # Checkouts may convert line endings; archives must not depend on that.
            archive.writestr(info, members[name].replace(b"\r\n", b"\n"))


def vsix_manifest(manifest):
    description = manifest["description"].replace("&", "&amp;").replace("<", "&lt;")
    return f"""<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011">
  <Metadata>
    <Identity Language="en-US" Id="{manifest['name']}" Version="{manifest['version']}" Publisher="{manifest['publisher']}"/>
    <DisplayName>{manifest['displayName']}</DisplayName>
    <Description xml:space="preserve">{description}</Description>
    <Categories>Other</Categories>
    <GalleryFlags>Public</GalleryFlags>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="{manifest['engines']['vscode']}"/>
      <Property Id="Microsoft.VisualStudio.Code.ExtensionDependencies" Value=""/>
      <Property Id="Microsoft.VisualStudio.Code.ExtensionPack" Value=""/>
      <Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="workspace"/>
      <Property Id="Microsoft.VisualStudio.Code.LocalizedLanguages" Value=""/>
    </Properties>
    <License>extension/LICENSE.txt</License>
  </Metadata>
  <Installation>
    <InstallationTarget Id="Microsoft.VisualStudio.Code"/>
  </Installation>
  <Dependencies/>
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/>
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true"/>
    <Asset Type="Microsoft.VisualStudio.Services.Content.License" Path="extension/LICENSE.txt" Addressable="true"/>
  </Assets>
</PackageManifest>
""".encode()


CONTENT_TYPES = b"""<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension=".json" ContentType="application/json"/><Default Extension=".js" ContentType="application/javascript"/><Default Extension=".md" ContentType="text/markdown"/><Default Extension=".txt" ContentType="text/plain"/><Default Extension=".vsixmanifest" ContentType="text/xml"/></Types>
"""


def package(output, root=ROOT):
    """Validate every manifest, then write the Chromium, Firefox and VS Code archives."""
    extensions = root / "extensions"
    version = cargo_version(root)
    license_text = read_source(root / "LICENSE")
    browser = extensions / "browser"
    vscode = extensions / "vscode"
    check_sources(browser, set())
    check_sources(vscode, {"vscode"})
    chromium = read_json(browser / "manifest.chromium.json")
    firefox = read_json(browser / "manifest.firefox.json")
    editor = read_json(vscode / "package.json")
    check_browser(chromium, version, firefox=False)
    check_browser(firefox, version, firefox=True)
    check_vscode(editor, version)
    output.mkdir(parents=True, exist_ok=True)
    shared = {name: read_source(browser / name) for name in BROWSER_FILES} | {"LICENSE": license_text}
    archives = {
        f"regen-dev-inspector-chromium-{version}.zip": shared | {"manifest.json": read_source(browser / "manifest.chromium.json")},
        f"regen-dev-inspector-firefox-{version}.zip": shared | {"manifest.json": read_source(browser / "manifest.firefox.json")},
        f"regen-ssg-{version}.vsix": {f"extension/{name}": read_source(vscode / name) for name in VSCODE_FILES}
        | {"extension/LICENSE.txt": license_text, "extension.vsixmanifest": vsix_manifest(editor), "[Content_Types].xml": CONTENT_TYPES},
    }
    for name, members in archives.items():
        write_zip(output / name, members)
    return sorted(output / name for name in archives)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "target" / "extensions")
    for path in package(parser.parse_args().output):
        print(path)


if __name__ == "__main__":
    main()
