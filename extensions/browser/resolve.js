// Pure source-resolution logic shared by the content script and unit tests.
// No DOM mutation, storage or network access happens here.
(function (root, factory) {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.RegenResolve = api;
  }
})(typeof globalThis === "object" ? globalThis : this, function () {
  "use strict";

  const DEFAULTS = Object.freeze({
    content: "ctrl",
    template: "alt",
    editorUrl: "vscode://critx.regen-ssg/open?root={root}&file={file}&line={line}&column={column}",
  });

  const MODIFIERS = ["ctrl", "alt", "shift", "meta"];

  function isString(value) {
    return typeof value === "string" && value.length > 0;
  }

  // Parse the dev provenance block; anything else leaves the extension inert.
  function readSource(document) {
    const element = document.getElementById("regen-dev-source");
    if (!element || element.getAttribute("type") !== "application/json") {
      return null;
    }
    let source;
    try {
      source = JSON.parse(element.textContent);
    } catch (_) {
      return null;
    }
    if (
      !source || source.format !== 1 || !isString(source.root) || !isString(source.page) ||
      !isString(source.template) || !isString(source.site) || !Array.isArray(source.entries)
    ) {
      return null;
    }
    const entries = source.entries.filter(
      (entry) => entry && isString(entry.file) && isString(entry.text) &&
        Number.isInteger(entry.line) && Number.isInteger(entry.column),
    );
    return { root: source.root, page: source.page, template: source.template, site: source.site, entries };
  }

  function normalize(text) {
    return String(text).replace(/\s+/g, " ").trim();
  }

  // Exact text wins; otherwise the longest scalar overlapping a candidate of at
  // least three characters. Candidates are tried in order; the page file is the fallback.
  function findContentEntry(source, candidates) {
    const entries = source.entries.map((entry) => ({ entry, text: normalize(entry.text) }));
    for (const candidate of candidates.map(normalize).filter((text) => text.length > 0)) {
      const exact = entries.find(({ text }) => text === candidate);
      if (exact) {
        return location(exact.entry.file, exact.entry.line, exact.entry.column);
      }
      let best = null;
      for (const { entry, text } of entries) {
        const overlaps = (text.length >= 3 && candidate.includes(text)) ||
          (candidate.length >= 3 && text.includes(candidate));
        if (overlaps && (!best || text.length > best.text.length)) {
          best = { entry, text };
        }
      }
      if (best) {
        return location(best.entry.file, best.entry.line, best.entry.column);
      }
    }
    return location(source.page, 1, 1);
  }

  function location(file, line, column) {
    return { file, line, column };
  }

  // Parse `templates/page.html:12:5`, falling back to the page template.
  function templateLocation(source, attribute) {
    const match = /^(templates\/.+):(\d+):(\d+)$/.exec(attribute || "");
    return match
      ? location(match[1], Number(match[2]), Number(match[3]))
      : location(source.template, 1, 1);
  }

  // Which mapping a click requests; exactly the configured modifier must be held.
  function modifierAction(event, settings) {
    const held = MODIFIERS.filter((name) => event[name + "Key"]);
    if (held.length !== 1) {
      return null;
    }
    if (held[0] === settings.content) {
      return "content";
    }
    return held[0] === settings.template ? "template" : null;
  }

  function editorUrl(template, root, target) {
    const absolute = (root.replace(/[\\/]+$/, "") + "/" + target.file).replace(/\\/g, "/");
    const values = {
      root: encodeURIComponent(root),
      file: encodeURIComponent(target.file),
      absolute: encodeURI(absolute).replace(/#/g, "%23").replace(/\?/g, "%3F"),
      line: String(target.line),
      column: String(target.column),
    };
    return template.replace(/\{(root|file|absolute|line|column)\}/g, (_, name) => values[name]);
  }

  function settingsFrom(stored) {
    const settings = Object.assign({}, DEFAULTS);
    for (const name of ["content", "template"]) {
      if (MODIFIERS.includes(stored && stored[name])) {
        settings[name] = stored[name];
      }
    }
    if (stored && isString(stored.editorUrl)) {
      settings.editorUrl = stored.editorUrl;
    }
    return settings;
  }

  return { DEFAULTS, MODIFIERS, readSource, normalize, findContentEntry, templateLocation, modifierAction, editorUrl, settingsFrom };
});
