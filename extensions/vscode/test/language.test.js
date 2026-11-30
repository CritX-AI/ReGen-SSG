"use strict";

const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { resolveContentDocument, resolveContentRequest } = require("../lib/open.js");
const { compareContentLanguages, findNodeByPath, runSourceMap, selectNode, sourcePoint, switchContentLanguage, validateSourceMap } = require("../lib/language.js");

const fixtureRoots = [];
test.after(() => {
  for (const root of fixtureRoots) fs.rmSync(root, { recursive: true, force: true });
});

function documentFor(filePath, text, version = 1) {
  const lines = text.split(/\r?\n/);
  return {
    uri: { scheme: "file", fsPath: filePath },
    languageId: "yaml",
    version,
    lineCount: lines.length,
    getText: () => text,
    lineAt: (line) => ({ text: lines[line] }),
  };
}

// Junctions need no privileges on Windows; POSIX uses ordinary directory symlinks.
function linkDirectory(target, link) {
  fs.symlinkSync(target, link, process.platform === "win32" ? "junction" : "dir");
}

function siteFixture() {
  const base = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), "regen-language-")));
  fixtureRoots.push(base);
  const site = path.join(base, "site");
  const outside = path.join(base, "outside.yaml");
  const outsideDirectory = path.join(base, "outside");
  fs.mkdirSync(path.join(site, "content", "en", "pages"), { recursive: true });
  fs.mkdirSync(path.join(site, "content", "de", "pages"), { recursive: true });
  fs.mkdirSync(outsideDirectory);
  fs.writeFileSync(path.join(site, "regen.toml"), "");
  fs.writeFileSync(path.join(site, "content", "en", "pages", "index.yaml"), "title: English\n");
  fs.writeFileSync(path.join(site, "content", "de", "pages", "index.yaml"), "title: Deutsch\n");
  fs.writeFileSync(outside, "title: Outside\n");
  fs.writeFileSync(path.join(outsideDirectory, "escape.yaml"), "title: Outside\n");
  return { base, site, outside, outsideDirectory };
}

function sourceMap() {
  return {
    format: 1,
    languages: [{ code: "en", name: "English" }, { code: "de", name: "Deutsch" }],
    nodes: [{
      path: ["title"],
      kind: "scalar",
      start: { line: 1, column: 1 },
      value: { line: 1, column: 8 },
      end: { line: 1, column: 15 },
    }],
  };
}

function fakeVscode(sourceDocument, targetDocument, picked) {
  const warnings = [];
  let shown = null;
  let quickPickCalls = 0;
  class Position {
    constructor(line, character) {
      this.line = line;
      this.character = character;
    }
  }
  class Range {
    constructor(start, end) {
      this.start = start;
      this.end = end;
    }
  }
  return {
    warnings,
    get shown() {
      return shown;
    },
    get quickPickCalls() {
      return quickPickCalls;
    },
    Position,
    Range,
    workspace: {
      isTrusted: true,
      openTextDocument: async () => targetDocument,
    },
    window: {
      activeTextEditor: { document: sourceDocument, selection: { active: { line: 0, character: 1 } } },
      showQuickPick: async (items) => {
        quickPickCalls += 1;
        return picked ? items.find((item) => item.language.code === picked) : undefined;
      },
      showWarningMessage: (message) => warnings.push(message),
      showTextDocument: async (document, options) => {
        shown = { document, options };
      },
    },
  };
}
function indexedLanguages(nodes, languages = [
  { code: "en", name: "English" },
  { code: "de", name: "Deutsch" },
  { code: "fr", name: "Français" },
]) {
  return { format: 1, languages, nodes };
}

function compareVscode(sourceDocument, targetDocuments, pickedCodes, {
  visibleTargets = [],
  onPick,
  cancelled = false,
  sourceEditor = { viewColumn: 1 },
} = {}) {
  const warnings = [];
  const shown = [];
  let activeEditor = { document: sourceDocument, selection: { active: { line: 1, character: 10 } }, ...sourceEditor };
  let visibleTextEditors = [
    activeEditor,
    ...visibleTargets.map(({ document, viewColumn }) => ({ document, viewColumn })),
  ];
  class Position {
    constructor(line, character) {
      this.line = line;
      this.character = character;
    }
  }
  class Range {
    constructor(start, end) {
      this.start = start;
      this.end = end;
    }
  }
  const documents = new Map(
    [sourceDocument, ...Object.values(targetDocuments)].map((document) => [document.uri.fsPath, document]),
  );
  const vscode = {
    warnings,
    shown,
    Position,
    Range,
    ViewColumn: { Beside: -2 },
    workspace: {
      isTrusted: true,
      openTextDocument: async (filePath) => documents.get(filePath),
    },
    window: {
      get activeTextEditor() {
        return activeEditor;
      },
      set activeTextEditor(value) {
        activeEditor = value;
      },
      tabGroups: { all: [{ viewColumn: 1 }] },
      showQuickPick: async (items, options) => {
        assert.equal(options.canPickMany, true);
        if (onPick) {
          onPick(vscode);
        }
        if (cancelled) {
          return undefined;
        }
        return pickedCodes.map((code) => items.find((item) => item.language.code === code));
      },
      showWarningMessage: (message) => warnings.push(message),
      showTextDocument: async (document, options) => {
        const editor = { document, viewColumn: options.viewColumn };
        shown.push({ document, options });
        visibleTextEditors = [
          ...visibleTextEditors.filter((candidate) => candidate.viewColumn !== editor.viewColumn),
          editor,
        ];
        vscode.window.visibleTextEditors = visibleTextEditors;
        if (!options.preserveFocus) {
          activeEditor = editor;
        }
        return editor;
      },
    },
  };
  return {
    ...vscode,
    get activeEditor() {
      return activeEditor;
    },
    setActiveEditor(value) {
      activeEditor = value;
      vscode.window.activeTextEditor = value;
    },
  };
}

test("selectNode chooses the deepest typed path and keeps string indexes distinct", () => {
  const nodes = [
    { path: [], start: { line: 1, column: 1 }, value: { line: 1, column: 1 }, end: { line: 4, column: 1 } },
    { path: ["data"], start: { line: 1, column: 1 }, value: { line: 1, column: 7 }, end: { line: 4, column: 1 } },
    { path: ["data", "cards"], start: { line: 2, column: 3 }, value: { line: 2, column: 10 }, end: { line: 4, column: 1 } },
    { path: ["data", "cards", 0], start: { line: 3, column: 3 }, value: { line: 3, column: 5 }, end: { line: 3, column: 20 } },
    { path: ["data", "cards", 0, "title"], start: { line: 3, column: 5 }, value: { line: 3, column: 12 }, end: { line: 3, column: 20 } },
  ];
  assert.deepEqual(selectNode(nodes, { line: 3, column: 12 }).path, ["data", "cards", 0, "title"]);
  assert.deepEqual(findNodeByPath(nodes, ["data", "cards", 0, "title"]).path, ["data", "cards", 0, "title"]);
  assert.equal(findNodeByPath(nodes, ["data", "cards", "0", "title"]), null);
});

test("cursor conversion handles UTF-16 positions and the end of a field", () => {
  const document = documentFor("/tmp/site/content/en/site.yaml", "title: 🦀 text\n");
  assert.deepEqual(sourcePoint(document, { line: 0, character: 7 }), { line: 1, column: 8 });
  assert.deepEqual(sourcePoint(document, { line: 0, character: 9 }), { line: 1, column: 9 });
  const node = { path: ["title"], kind: "scalar", start: { line: 1, column: 8 }, value: { line: 1, column: 8 }, end: { line: 1, column: 10 } };
  assert.equal(selectNode([node], { line: 1, column: 8 }), node);
  assert.equal(selectNode([node], { line: 1, column: 10 }), node);
  assert.equal(selectNode([node], { line: 1, column: 11 }), null);
});

test("a scalar-end caret keeps its nested field without crossing into the next key", () => {
  const parent = { path: ["data"], kind: "mapping", start: { line: 1, column: 1 }, end: { line: 5, column: 1 } };
  const scalar = { path: ["data", "title"], kind: "scalar", start: { line: 2, column: 3 }, end: { line: 2, column: 20 } };
  const block = { path: ["data", "body"], kind: "scalar", start: { line: 3, column: 3 }, end: { line: 5, column: 1 } };
  const next = { path: ["next"], kind: "scalar", start: { line: 5, column: 1 }, end: { line: 5, column: 15 } };
  const nodes = [parent, scalar, block, next];
  assert.equal(selectNode(nodes, scalar.end), scalar);
  assert.equal(selectNode(nodes, block.end), next);
});

test("content containment rejects outside files and symlinked content", () => {
  const { site, outside, outsideDirectory } = siteFixture();
  const currentPath = path.join(site, "content", "en", "pages", "index.yaml");
  const current = resolveContentDocument(currentPath, [site]);
  assert.deepEqual(
    { language: current.language, localePath: current.localePath },
    { language: "en", localePath: "pages/index.yaml" },
  );
  const target = resolveContentRequest(site, "content/de/pages/index.yaml", [site]);
  assert.equal(target.language, "de");
  assert.throws(() => resolveContentDocument(outside, [site]), /local ReGen YAML content/);
  const escapingDirectory = path.join(site, "content", "en", "pages", "escape");
  linkDirectory(outsideDirectory, escapingDirectory);
  const escaping = path.join(escapingDirectory, "escape.yaml");
  assert.throws(() => resolveContentDocument(escaping, [site]), /outside the site's content|symlinked/);
  const internalDirectory = path.join(site, "content", "en", "pages", "internal");
  linkDirectory(path.join(site, "content", "en", "pages"), internalDirectory);
  const internal = path.join(internalDirectory, "index.yaml");
  assert.throws(() => resolveContentDocument(internal, [site]), /symlinked ReGen content/);
  assert.throws(() => resolveContentRequest(site, "content/de/pages/missing.yaml", [site]), /does not exist/);
});

test("quoted slash keys cannot collide with nested typed paths", () => {
  const index = sourceMap();
  index.nodes = [["a/s:b"], ["a", "b"], ["0"], [0]].map((path, line) => ({
    path,
    kind: "scalar",
    start: { line: line + 1, column: 1 },
    value: { line: line + 1, column: 8 },
    end: { line: line + 1, column: 15 },
  }));
  const nodes = validateSourceMap(index).nodes;
  assert.deepEqual(selectNode(nodes, { line: 1, column: 10 }).path, ["a/s:b"]);
  assert.deepEqual(selectNode(nodes, { line: 2, column: 10 }).path, ["a", "b"]);
  assert.notEqual(findNodeByPath(nodes, ["0"]), findNodeByPath(nodes, [0]));
  index.nodes.push({ ...index.nodes[0] });
  assert.throws(() => validateSourceMap(index));
});

test("a helper exiting before consuming stdin cannot crash the editor host", async () => {
  const { site } = siteFixture();
  fs.writeFileSync(path.join(site, "source-map"), "process.exit(7);");
  await assert.rejects(runSourceMap({
    executable: process.execPath,
    site,
    text: "x".repeat(1024 * 1024),
  }));
});

for (const boundary of ["timeout", "output"]) {
  test(`a helper exceeding its ${boundary} bound is terminated`, { timeout: 5000 }, async (t) => {
    const { site } = siteFixture();
    fs.writeFileSync(path.join(site, "source-map"),
      'process.on("SIGTERM", () => {}); process.stdout.write(' +
      (boundary === "output" ? '"x".repeat(4096)' : '"ready"') +
      '); setInterval(() => {}, 100);');
    let closed;
    let started = false;
    await assert.rejects(runSourceMap({
      executable: process.execPath,
      site,
      text: "title: English\n",
      timeoutMs: 1000,
      outputLimitBytes: 1024,
      spawnProcess: (...args) => {
        const child = spawn(...args);
        t.after(() => child.kill("SIGKILL"));
        child.stdout.once("data", () => { started = true; });
        closed = once(child, "close");
        return child;
      },
    }));
    await closed;
    assert.equal(started, true);
  });
}

test("source-map failures are actionable and do not open a document", async () => {
  const { site } = siteFixture();
  const sourcePath = path.join(site, "content", "en", "pages", "index.yaml");
  const sourceDocument = documentFor(sourcePath, "title: English\n");
  const targetDocument = documentFor(path.join(site, "content", "de", "pages", "index.yaml"), "title: Deutsch\n");
  const vscode = fakeVscode(sourceDocument, targetDocument);
  await switchContentLanguage(vscode, {
    knownSiteRoots: () => [site],
    executable: () => "regen",
    sourceMap: async () => { throw new Error("invalid YAML"); },
  });
  assert.equal(vscode.warnings.length, 1);
  assert.equal(vscode.quickPickCalls, 0);
  assert.equal(vscode.shown, null);
});

test("cancellation leaves the editor untouched", async () => {
  const { site } = siteFixture();
  const sourcePath = path.join(site, "content", "en", "pages", "index.yaml");
  const sourceDocument = documentFor(sourcePath, "title: English\n");
  const targetDocument = documentFor(path.join(site, "content", "de", "pages", "index.yaml"), "title: Deutsch\n");
  const vscode = fakeVscode(sourceDocument, targetDocument);
  await switchContentLanguage(vscode, {
    knownSiteRoots: () => [site],
    executable: () => "regen",
    sourceMap: async () => sourceMap(),
  });
  assert.equal(vscode.quickPickCalls, 1);
  assert.equal(vscode.shown, null);
  assert.deepEqual(vscode.warnings, []);
});

test("switching indexes the unsaved counterpart and opens its exact value", async () => {
  const { site } = siteFixture();
  const sourcePath = path.join(site, "content", "en", "pages", "index.yaml");
  const targetPath = path.join(site, "content", "de", "pages", "index.yaml");
  const sourceDocument = documentFor(sourcePath, "title: English\n");
  const targetDocument = documentFor(targetPath, "# local draft\n\ntitle: 🦀 Deutsch\n", 7);
  const vscode = fakeVscode(sourceDocument, targetDocument, "de");
  const targetIndex = sourceMap();
  targetIndex.nodes[0] = {
    ...targetIndex.nodes[0],
    start: { line: 3, column: 1 },
    value: { line: 3, column: 8 },
    end: { line: 3, column: 17 },
  };
  await switchContentLanguage(vscode, {
    knownSiteRoots: () => [site],
    executable: () => "regen",
    sourceMap: async ({ text }) => {
      if (text === sourceDocument.getText()) return sourceMap();
      if (text === targetDocument.getText()) return targetIndex;
      throw new Error("an obsolete disk buffer was indexed");
    },
  });
  assert.equal(vscode.shown.document, targetDocument);
  assert.equal(vscode.warnings.length, 0);
  assert.equal(vscode.shown.options.selection.start.line, 2);
  assert.equal(vscode.shown.options.selection.start.character, 7);
  assert.equal(vscode.shown.options.selection.end.line, 2);
  assert.equal(vscode.shown.options.selection.end.character, 7);
});

function comparisonFixture() {
  const { site } = siteFixture();
  const sourcePath = path.join(site, "content", "en", "pages", "index.yaml");
  const dePath = path.join(site, "content", "de", "pages", "index.yaml");
  const frPath = path.join(site, "content", "fr", "pages", "index.yaml");
  fs.mkdirSync(path.join(site, "content", "fr", "pages"), { recursive: true });
  const sourceText = "data:\n  title: English\n";
  const deText = "# local draft\n\ndata:\n  title: Deutsch\n";
  const frText = "data:\n  title: Français\n";
  fs.writeFileSync(sourcePath, sourceText);
  fs.writeFileSync(dePath, "data:\n  title: Deutsch\n");
  fs.writeFileSync(frPath, frText);
  const sourceDocument = documentFor(sourcePath, sourceText, 4);
  const deDocument = documentFor(dePath, deText, 7);
  const frDocument = documentFor(frPath, frText, 8);
  const sourceIndex = indexedLanguages([{
    path: ["data", "title"],
    kind: "scalar",
    start: { line: 2, column: 3 },
    value: { line: 2, column: 10 },
    end: { line: 2, column: 17 },
  }]);
  const deIndex = indexedLanguages([{
    path: ["data", "title"],
    kind: "scalar",
    start: { line: 4, column: 3 },
    value: { line: 4, column: 10 },
    end: { line: 4, column: 17 },
  }]);
  const frIndex = indexedLanguages([{
    path: ["data", "title"],
    kind: "scalar",
    start: { line: 2, column: 3 },
    value: { line: 2, column: 10 },
    end: { line: 2, column: 18 },
  }]);
  return {
    site,
    sourceText,
    deText,
    frText,
    sourceDocument,
    deDocument,
    frDocument,
    sourceIndex,
    deIndex,
    frIndex,
    documents: { de: deDocument, fr: frDocument },
  };
}

function comparisonOptions(fixture, extra = {}) {
  return {
    knownSiteRoots: () => [fixture.site],
    executable: () => "regen",
    sourceMap: async ({ text }) => ({
      [fixture.sourceText]: fixture.sourceIndex,
      [fixture.deText]: fixture.deIndex,
      [fixture.frText]: fixture.frIndex,
    }[text]),
    ...extra,
  };
}

test("comparison keeps the source focused, opens exact unsaved values, and reuses groups", async () => {
  const fixture = comparisonFixture();
  const vscode = compareVscode(fixture.sourceDocument, fixture.documents, ["de", "fr"]);
  const options = comparisonOptions(fixture);
  await compareContentLanguages(vscode, options);
  assert.equal(vscode.shown.length, 2);
  assert.deepEqual(vscode.shown.map((entry) => entry.document), [fixture.deDocument, fixture.frDocument]);
  assert.deepEqual(vscode.shown.map((entry) => entry.options.viewColumn), [2, 3]);
  assert.deepEqual(
    vscode.shown.map((entry) => [entry.options.selection.start.line, entry.options.selection.start.character]),
    [[3, 9], [1, 9]],
  );
  assert.equal(vscode.activeEditor.document, fixture.sourceDocument);
  assert.equal(fixture.sourceDocument.getText(), fixture.sourceText);
  assert.equal(fixture.deDocument.getText(), fixture.deText);
  assert.equal(fixture.frDocument.getText(), fixture.frText);

  await compareContentLanguages(vscode, options);
  assert.equal(vscode.shown.length, 4);
  assert.deepEqual(vscode.shown.slice(2).map((entry) => entry.options.viewColumn), [2, 3]);
  assert.equal(vscode.activeEditor.document, fixture.sourceDocument);
  assert.deepEqual(vscode.warnings, []);
});

test("comparison cancellation does not open or save any buffer", async () => {
  const fixture = comparisonFixture();
  const vscode = compareVscode(fixture.sourceDocument, fixture.documents, ["de"], { cancelled: true });
  await compareContentLanguages(vscode, comparisonOptions(fixture));
  assert.equal(vscode.shown.length, 0);
  assert.deepEqual(vscode.warnings, []);
});

test("comparison aborts when the captured source editor becomes stale", async () => {
  const fixture = comparisonFixture();
  const replacement = documentFor(path.join(fixture.site, "content", "en", "pages", "other.yaml"), "data:\n  title: Other\n", 9);
  const vscode = compareVscode(fixture.sourceDocument, fixture.documents, ["de"], {
    onPick: (api) => {
      api.window.activeTextEditor = { document: replacement, selection: { active: { line: 1, character: 10 } } };
    },
  });
  await compareContentLanguages(vscode, comparisonOptions(fixture));
  assert.equal(vscode.shown.length, 0);
  assert.equal(vscode.warnings.length, 1);
  assert.match(vscode.warnings[0], /active YAML buffer changed/);
});

test("comparison reports a missing or invalid language without opening a wrong counterpart", async () => {
  const fixture = comparisonFixture();
  const vscode = compareVscode(fixture.sourceDocument, fixture.documents, ["de", "fr"]);
  const invalidFrIndex = indexedLanguages(fixture.frIndex.nodes, [
    { code: "en", name: "English" },
    { code: "de", name: "Deutsch" },
  ]);
  await compareContentLanguages(vscode, comparisonOptions(fixture, {
    sourceMap: async ({ text }) => {
      if (text === fixture.frText) return invalidFrIndex;
      return {
        [fixture.sourceText]: fixture.sourceIndex,
        [fixture.deText]: fixture.deIndex,
      }[text];
    },
  }));
  assert.deepEqual(vscode.shown.map((entry) => entry.document), [fixture.deDocument]);
  assert.equal(vscode.warnings.length, 1);
  assert.match(vscode.warnings[0], /Français counterpart is not configured/);
});

test("comparison reports a missing counterpart per language", async () => {
  const fixture = comparisonFixture();
  const vscode = compareVscode(fixture.sourceDocument, fixture.documents, ["de", "fr"]);
  await compareContentLanguages(vscode, comparisonOptions(fixture, {
    resolveTarget: (root, relativePath, roots) => {
      if (relativePath.includes("/fr/")) {
        throw new Error("does not exist");
      }
      return resolveContentRequest(root, relativePath, roots);
    },
  }));
  assert.deepEqual(vscode.shown.map((entry) => entry.document), [fixture.deDocument]);
  assert.equal(vscode.warnings.length, 1);
  assert.match(vscode.warnings[0], /Français counterpart is unavailable: does not exist/);
});

test("comparison rejects a target that changes while its unsaved buffer is indexed", async () => {
  const fixture = comparisonFixture();
  let currentText = fixture.deText;
  fixture.deDocument.getText = () => currentText;
  const vscode = compareVscode(fixture.sourceDocument, fixture.documents, ["de"]);
  await compareContentLanguages(vscode, comparisonOptions(fixture, {
    sourceMap: async ({ text }) => {
      if (text === fixture.deText) {
        currentText = "# changed while indexing\n";
        fixture.deDocument.version = 10;
        return fixture.deIndex;
      }
      return fixture.sourceIndex;
    },
  }));
  assert.equal(vscode.shown.length, 0);
  assert.equal(vscode.warnings.length, 1);
  assert.match(vscode.warnings[0], /Deutsch counterpart changed/);
});
