"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const resolve = require("../resolve.js");

function contentClick(text, authoredText, entries, {
  action = "content", template = "templates/partials/heading.html:12:5", attributes = {},
} = {}) {
  const listeners = new Map();
  const caret = { nodeType: 3, data: text };
  const getAttribute = (name) => name === "data-regen-template" ? template : attributes[name] ?? null;
  const getBoundingClientRect = () => ({ left: 10, top: 10, width: 100, height: 20 });
  const authored = { textContent: authoredText, getAttribute, getBoundingClientRect };
  const element = {
    nodeType: 1,
    textContent: text,
    contains: (node) => node === caret,
    hasAttribute: (name) => Object.hasOwn(attributes, name),
    getAttribute,
    getBoundingClientRect,
    closest: () => template ? (authoredText === null ? element : authored) : null,
  };
  const source = {
    format: 1, root: "/example", page: "content/en/pages/index.yaml",
    template: "templates/page.html", site: "content/en/site.yaml", entries,
  };
  let opened;
  let prevented = false;
  let stopped = false;
  const context = {
    RegenResolve: resolve,
    Node: { ELEMENT_NODE: 1, TEXT_NODE: 3 },
    document: {
      getElementById: (id) => id === "regen-dev-source" ? {
        getAttribute: () => "application/json", textContent: JSON.stringify(source),
      } : null,
      createElement: () => ({ style: {}, append() {}, contains: () => false }),
      documentElement: { append() {} },
      caretPositionFromPoint: () => ({ offsetNode: caret }),
    },
    chrome: { storage: {
      sync: { get: () => Promise.resolve({}) }, onChanged: { addListener() {} },
    } },
    addEventListener: (name, listener) => listeners.set(name, listener),
    location: { assign: (url) => { opened = new URL(url); } },
  };
  vm.runInNewContext(fs.readFileSync(path.join(__dirname, "../content.js"), "utf8"), context);
  const event = {
    target: element, button: 0, ctrlKey: action === "content", altKey: action === "template",
    clientX: 10, clientY: 10,
    preventDefault() { prevented = true; },
    stopImmediatePropagation() { stopped = true; },
  };
  listeners.get("mousemove")(event);
  listeners.get("click")(event);
  return {
    location: opened ? {
      file: opened.searchParams.get("file"),
      line: Number(opened.searchParams.get("line")),
      column: Number(opened.searchParams.get("column")),
    } : null,
    prevented, stopped,
  };
}

test("a generated character resolves the exact scalar of its authored heading", () => {
  assert.deepEqual(contentClick("e", "Stories through a lens.", [
    { file: "content/en/site.yaml", line: 27, column: 15, text: "Stories through a lens." },
  ]).location, { file: "content/en/site.yaml", line: 27, column: 15 });
});

test("a generated child does not borrow unrelated text from its authored container", () => {
  assert.deepEqual(contentClick("Continue", "Continue A much longer neighbouring label", [
    { file: "content/en/site.yaml", line: 8, column: 3, text: "Continue" },
    { file: "content/en/site.yaml", line: 11, column: 3, text: "A much longer neighbouring label" },
  ]).location, { file: "content/en/site.yaml", line: 8, column: 3 });
});

test("unmapped graphics and navigation labels stay in content mode without opening a file", () => {
  const entries = [
    { file: "content/en/pages/index.yaml", line: 2, column: 14, text: "Technical methods for Agentic Workflows and trustworthy autonomous systems." },
    { file: "content/en/pages/index.yaml", line: 6, column: 14, text: "home" },
  ];
  for (const [text, attributes] of [
    ["Agentic Workflows", {}],
    ["", { src: "/assets/identity/brand-mark.svg" }],
    ["", { href: "/assets/icons/ui.svg#workflow" }],
    ["", { "aria-label": "CritX.ai home" }],
  ]) {
    const result = contentClick(text, null, entries, { attributes });
    assert.equal(result.location, null);
    assert.equal(result.prevented, true);
    assert.equal(result.stopped, true);
  }
});

test("content and template actions remain separate, including missing annotations", () => {
  const entries = [{ file: "content/en/site.yaml", line: 4, column: 7, text: "Home" }];
  const content = contentClick("Home", null, entries);
  assert.deepEqual(content.location, { file: "content/en/site.yaml", line: 4, column: 7 });
  const template = contentClick("Home", null, entries, { action: "template" });
  assert.deepEqual(template.location, { file: "templates/partials/heading.html", line: 12, column: 5 });
  const unavailable = contentClick("Home", null, entries, { action: "template", template: null });
  assert.equal(unavailable.location, null);
  assert.equal(unavailable.prevented, true);
});

test("ordinary clicks retain their browser and page behavior", () => {
  const result = contentClick("Home", null, [], { action: null });
  assert.equal(result.location, null);
  assert.equal(result.prevented, false);
  assert.equal(result.stopped, false);
});

test("a generated graphic does not inherit its container's content text", () => {
  const result = contentClick("", "Home", [
    { file: "content/en/site.yaml", line: 4, column: 7, text: "Home" },
  ]);
  assert.equal(result.location, null);
  assert.equal(result.prevented, true);
});

test("rendered bindings distinguish repeated navigation labels and generated animation spans", () => {
  const entries = [
    { file: "content/de/site.yaml", line: 5, column: 10, text: "About" },
    { file: "content/de/site.yaml", line: 20, column: 10, text: "About" },
  ];
  for (const [text, authoredText] of [["About", null], ["A", "AboutAbout"]]) {
    assert.deepEqual(contentClick(text, authoredText, entries, {
      attributes: { "data-regen-content": "content/de/site.yaml:20:10" },
    }).location, { file: "content/de/site.yaml", line: 20, column: 10 });
  }
});

test("an unresolved render binding cannot fall through to an unrelated equal label", () => {
  const entries = [{ file: "content/en/site.yaml", line: 4, column: 7, text: "Home" }];
  for (const binding of ["", "content/en/site.yaml:99:1", "templates/nav.html:4:7"]) {
    const result = contentClick("Home", null, entries, {
      attributes: { "data-regen-content": binding },
    });
    assert.equal(result.location, null);
    assert.equal(result.prevented, true);
  }
});

test("a generated graphic cannot inherit an explicit text binding", () => {
  const result = contentClick("", "Home", [
    { file: "content/en/site.yaml", line: 4, column: 7, text: "Home" },
  ], { attributes: { "data-regen-content": "content/en/site.yaml:4:7" } });
  assert.equal(result.location, null);
});
