"use strict";
// Run with: node --test "extensions/**/*.test.js" (Node 22+, or VS Code Electron with ELECTRON_RUN_AS_NODE=1).
const assert = require("node:assert/strict");
const test = require("node:test");
const resolve = require("../resolve.js");

function documentWith(element) {
  return { getElementById: (id) => (id === "regen-dev-source" ? element : null) };
}

function block(json, type = "application/json") {
  return { getAttribute: (name) => (name === "type" ? type : null), textContent: json };
}

const SOURCE = {
  format: 1,
  root: "D:\\sites\\poem",
  page: "content/en/pages/index.yaml",
  template: "templates/page.html",
  site: "content/en/site.yaml",
  entries: [
    { file: "content/en/pages/index.yaml", path: "title", line: 1, column: 8, text: "Wanderer’s Night-Song II" },
    { file: "content/en/pages/index.yaml", path: "data.lines[1]", line: 8, column: 7, text: "Is quiet now," },
    { file: "content/en/pages/index.yaml", path: "data.credit", line: 14, column: 11, text: "Johann Wolfgang von Goethe · Translated" },
    { file: "content/en/site.yaml", path: "nav", line: 2, column: 6, text: "Home" },
    { file: "content/en/site.yaml", path: "dup", line: 3, column: 6, text: "Is quiet now," },
  ],
};

test("pages without a valid dev source block stay inert", () => {
  assert.equal(resolve.readSource(documentWith(null)), null);
  assert.equal(resolve.readSource(documentWith(block(JSON.stringify(SOURCE), "text/javascript"))), null);
  assert.equal(resolve.readSource(documentWith(block("{not json"))), null);
  assert.equal(resolve.readSource(documentWith(block(JSON.stringify({ ...SOURCE, format: 2 })))), null);
  assert.equal(resolve.readSource(documentWith(block(JSON.stringify({ ...SOURCE, root: "" })))), null);
  assert.equal(resolve.readSource(documentWith(block("null"))), null);
});

test("a valid block keeps only well-formed entries", () => {
  const malformed = { ...SOURCE, entries: [...SOURCE.entries, { file: "x", text: "y", line: "1", column: 1 }, null] };
  const source = resolve.readSource(documentWith(block(JSON.stringify(malformed))));
  assert.equal(source.entries.length, SOURCE.entries.length);
  assert.equal(source.root, SOURCE.root);
});

test("exact text wins, page entries before site entries", () => {
  assert.deepEqual(resolve.findContentEntry(SOURCE, ["  Is quiet\n now, "]), { file: "content/en/pages/index.yaml", line: 8, column: 7 });
  assert.deepEqual(resolve.findContentEntry(SOURCE, ["Home"]), { file: "content/en/site.yaml", line: 2, column: 6 });
});

test("overlaps choose the longest scalar and later candidates are fallbacks", () => {
  // Rendered text containing a scalar (credit plus extra markup text).
  assert.deepEqual(
    resolve.findContentEntry(SOURCE, ["Johann Wolfgang von Goethe · Translated by Henry Wadsworth Longfellow"]),
    { file: "content/en/pages/index.yaml", line: 14, column: 11 },
  );
  // A fragment of a scalar, such as one text node of a longer value.
  assert.deepEqual(resolve.findContentEntry(SOURCE, ["Night-Song"]), { file: "content/en/pages/index.yaml", line: 1, column: 8 });
  // Too-short fragments and empty candidates fall through to the next candidate.
  assert.deepEqual(resolve.findContentEntry(SOURCE, ["Is", "", "Home"]), { file: "content/en/site.yaml", line: 2, column: 6 });
  assert.deepEqual(resolve.findContentEntry(SOURCE, ["unrelated"]), { file: "content/en/pages/index.yaml", line: 1, column: 1 });
});

test("template attributes parse with a page-template fallback", () => {
  assert.deepEqual(resolve.templateLocation(SOURCE, "templates/partials/nav.html:12:5"), { file: "templates/partials/nav.html", line: 12, column: 5 });
  assert.deepEqual(resolve.templateLocation(SOURCE, "content/x.yaml:1:1"), { file: "templates/page.html", line: 1, column: 1 });
  assert.deepEqual(resolve.templateLocation(SOURCE, null), { file: "templates/page.html", line: 1, column: 1 });
});

test("exactly the configured modifier selects an action", () => {
  const settings = resolve.settingsFrom(null);
  assert.equal(resolve.modifierAction({ ctrlKey: true }, settings), "content");
  assert.equal(resolve.modifierAction({ altKey: true }, settings), "template");
  assert.equal(resolve.modifierAction({ ctrlKey: true, altKey: true }, settings), null);
  assert.equal(resolve.modifierAction({ shiftKey: true }, settings), null);
  assert.equal(resolve.modifierAction({}, settings), null);
  const custom = resolve.settingsFrom({ content: "meta", template: "shift", editorUrl: "x" });
  assert.equal(resolve.modifierAction({ metaKey: true }, custom), "content");
  assert.equal(resolve.modifierAction({ shiftKey: true }, custom), "template");
  assert.equal(custom.editorUrl, "x");
  assert.deepEqual(resolve.settingsFrom({ content: "hyper", editorUrl: "" }), resolve.DEFAULTS);
});

test("editor URLs encode every placeholder", () => {
  const target = { file: "content/en/pages/a b#?.yaml", line: 3, column: 9 };
  assert.equal(
    resolve.editorUrl(resolve.DEFAULTS.editorUrl, "D:\\sites\\my poem", target),
    "vscode://critx.regen-ssg/open?root=D%3A%5Csites%5Cmy%20poem&file=content%2Fen%2Fpages%2Fa%20b%23%3F.yaml&line=3&column=9",
  );
  assert.equal(
    resolve.editorUrl("vscode://file/{absolute}:{line}:{column}", "D:\\sites\\my poem\\", target),
    "vscode://file/D:/sites/my%20poem/content/en/pages/a%20b%23%3F.yaml:3:9",
  );
});
