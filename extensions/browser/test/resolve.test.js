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

test("invalid source coordinates cannot produce editor navigation", () => {
  const invalid = [0, -1, 1.5, Number.MAX_SAFE_INTEGER + 1, "1"];
  const malformed = {
    ...SOURCE,
    entries: [...SOURCE.entries, null, ...invalid.flatMap((value) => [
      { file: "content/en/site.yaml", text: "Invalid line", line: value, column: 1 },
      { file: "content/en/site.yaml", text: "Invalid column", line: 1, column: value },
    ])],
  };
  const source = resolve.readSource(documentWith(block(JSON.stringify(malformed))));
  assert.equal(resolve.findContentEntry(source, ["Invalid line"]), null);
  assert.equal(resolve.findContentEntry(source, ["Invalid column"]), null);
  assert.deepEqual(resolve.findContentEntry(source, ["Home"]), {
    file: "content/en/site.yaml", line: 2, column: 6,
  });
});

test("only an unambiguous whole scalar identifies content", () => {
  assert.deepEqual(resolve.findContentEntry(SOURCE, ["  Wanderer’s\n Night-Song II "]), {
    file: "content/en/pages/index.yaml", line: 1, column: 8,
  });
  assert.deepEqual(resolve.findContentEntry(SOURCE, ["Unknown label", "", "Home"]), {
    file: "content/en/site.yaml", line: 2, column: 6,
  });
  assert.equal(resolve.findContentEntry(SOURCE, ["Is quiet now,"]), null);
  assert.equal(resolve.findContentEntry(SOURCE, ["unrelated"]), null);
  assert.equal(resolve.findContentEntry(SOURCE, []), null);
});

test("fragments and surrounding text cannot manufacture a content binding", () => {
  for (const text of [
    "Night-Song",
    "Johann Wolfgang von Goethe · Translated by Henry Wadsworth Longfellow",
    "Homepage",
  ]) {
    assert.equal(resolve.findContentEntry(SOURCE, [text]), null);
  }
});

test("template navigation requires an actual positive source location", () => {
  assert.deepEqual(resolve.templateLocation("templates/partials/nav.html:12:5"), {
    file: "templates/partials/nav.html", line: 12, column: 5,
  });
  for (const attribute of [
    null, "", "content/x.yaml:1:1", "templates/page.html:0:5",
    "templates/page.html:1:0", "templates/page.html:9007199254740992:1",
  ]) {
    assert.equal(resolve.templateLocation(attribute), null);
  }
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
  const duplicate = resolve.settingsFrom({ content: "ctrl", template: "ctrl", editorUrl: "x" });
  assert.equal(resolve.modifierAction({ [duplicate.content + "Key"]: true }, duplicate), "content");
  assert.equal(resolve.modifierAction({ [duplicate.template + "Key"]: true }, duplicate), "template");
  assert.match(resolve.validateSettings({ content: "ctrl", template: "ctrl", editorUrl: "x" }), /different modifiers/);
  assert.match(resolve.validateSettings({ content: "ctrl", template: "alt", editorUrl: "" }), /non-empty editor URL/);
  assert.equal(resolve.validateSettings({ content: "ctrl", template: "alt", editorUrl: "vscodium://critx.regen-ssg/open?file={file}" }), null);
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
