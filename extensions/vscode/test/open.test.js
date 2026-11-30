"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { resolveOpenRequest, documentPosition } = require("../lib/open.js");
const { findSiteRoots } = require("../lib/sites.js");

// Junctions need no privileges on Windows; POSIX uses ordinary directory symlinks.
function linkDirectory(target, link) {
  fs.symlinkSync(target, link, process.platform === "win32" ? "junction" : "dir");
}

function fixture() {
  const base = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), "regen-open-")));
  const site = path.join(base, "site");
  const outside = path.join(base, "outside");
  fs.mkdirSync(path.join(site, "content", "en", "pages"), { recursive: true });
  fs.mkdirSync(path.join(site, "templates"), { recursive: true });
  fs.mkdirSync(outside);
  fs.writeFileSync(path.join(site, "regen.toml"), "");
  fs.writeFileSync(path.join(site, "content", "en", "pages", "index.yaml"), "title: x\n");
  fs.writeFileSync(path.join(site, "templates", "page.html"), "<p></p>\n");
  fs.writeFileSync(path.join(site, "secret.txt"), "");
  fs.writeFileSync(path.join(outside, "secret.yaml"), "");
  linkDirectory(outside, path.join(site, "content", "escape"));
  return { base, site, outside };
}

function query(parameters) {
  return new URLSearchParams(parameters).toString();
}

test("valid requests resolve to the real file with positions", () => {
  const { site } = fixture();
  const request = resolveOpenRequest(query({ root: site, file: "content/en/pages/index.yaml", line: "3", column: "7" }), [site]);
  assert.deepEqual(request, { path: path.join(site, "content", "en", "pages", "index.yaml"), line: 3, column: 7 });
  const template = resolveOpenRequest(query({ root: site, file: "templates/page.html" }), [site]);
  assert.deepEqual([template.line, template.column], [1, 1]);
});

test("source columns map Unicode scalars to VS Code UTF-16 positions", () => {
  const lines = ["A 🦀 value", "last"];
  const document = {
    lineCount: lines.length,
    lineAt: (line) => ({ text: lines[line] }),
  };
  assert.deepEqual(documentPosition(document, 1, 4), { line: 0, character: 4 });
  assert.deepEqual(documentPosition(document, 1, 99), { line: 0, character: lines[0].length });
  assert.deepEqual(documentPosition(document, 99, 1), { line: 1, character: 0 });
});

test("the URI can only select a known workspace site root", () => {
  const { base, site, outside } = fixture();
  const file = "content/en/pages/index.yaml";
  assert.throws(() => resolveOpenRequest(query({ root: site, file }), []), /unknown ReGen site root/);
  assert.throws(() => resolveOpenRequest(query({ root: outside, file }), [site]), /unknown ReGen site root/);
  assert.throws(() => resolveOpenRequest(query({ root: path.join(base, "missing"), file }), [site]), /unknown ReGen site root/);
  assert.throws(() => resolveOpenRequest(query({ file }), [site]), /root and file are required/);
  assert.throws(() => resolveOpenRequest(query({ root: site }), [site]), /root and file are required/);
});

test("paths must stay below content or templates", () => {
  const { site } = fixture();
  const rejected = [
    "secret.txt",
    "regen.toml",
    "content",
    "content/../secret.txt",
    "content/./en/pages/index.yaml",
    "content//en/pages/index.yaml",
    "content\\en\\pages\\index.yaml",
    "/etc/passwd",
    "C:/Windows/win.ini",
    "assets/site.css",
  ];
  for (const file of rejected) {
    assert.throws(() => resolveOpenRequest(query({ root: site, file }), [site]), /below content\/ or templates\//, file);
  }
});

test("links escaping the site, directories and missing files are rejected", () => {
  const { base, site } = fixture();
  assert.throws(() => resolveOpenRequest(query({ root: site, file: "content/escape/secret.yaml" }), [site]), /outside the site's content\//);
  fs.rmSync(path.join(site, "templates"), { recursive: true });
  fs.mkdirSync(path.join(base, "elsewhere"));
  fs.writeFileSync(path.join(base, "elsewhere", "page.html"), "");
  linkDirectory(path.join(base, "elsewhere"), path.join(site, "templates"));
  assert.throws(() => resolveOpenRequest(query({ root: site, file: "templates/page.html" }), [site]), /outside the site's templates\//);
  assert.throws(() => resolveOpenRequest(query({ root: site, file: "content/en" }), [site]), /not a regular file/);
  assert.throws(() => resolveOpenRequest(query({ root: site, file: "content/en/missing.yaml" }), [site]), /does not exist/);
});

test("positions must be positive integers", () => {
  const { site } = fixture();
  const file = "content/en/pages/index.yaml";
  for (const line of ["0", "-1", "1.5", "x"]) {
    assert.throws(() => resolveOpenRequest(query({ root: site, file, line }), [site]), /positive integers/);
  }
});

test("site discovery finds regen.toml directories within the depth bound", () => {
  const { base, site } = fixture();
  fs.mkdirSync(path.join(base, "a", "b", "c", "d"), { recursive: true });
  fs.writeFileSync(path.join(base, "a", "b", "regen.toml"), "");
  fs.writeFileSync(path.join(base, "a", "b", "c", "d", "regen.toml"), "");
  fs.mkdirSync(path.join(base, "node_modules", "pkg"), { recursive: true });
  fs.writeFileSync(path.join(base, "node_modules", "pkg", "regen.toml"), "");
  assert.deepEqual(findSiteRoots([base], 2), [path.join(base, "a", "b"), site].sort());
  assert.deepEqual(findSiteRoots([path.join(base, "missing")]), []);
  assert.deepEqual(findSiteRoots([site, site]), [site]);
});

test("site discovery ignores roots removed during realpath", () => {
  const fileSystem = {
    readdirSync: () => [{ name: "regen.toml", isFile: () => true }],
    realpathSync: { native: () => { throw new Error("ENOENT"); } },
  };
  assert.deepEqual(findSiteRoots(["/gone"], 0, fileSystem), []);
});
