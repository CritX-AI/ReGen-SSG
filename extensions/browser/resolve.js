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

  function isEditorUrl(value) {
    return isString(value) && !/[\u0000-\u001f\u007f]/.test(value);
  }

  function validateSettings(stored) {
    if (!stored || !MODIFIERS.includes(stored.content) || !MODIFIERS.includes(stored.template)) {
      return "Choose one supported modifier for each source.";
    }
    if (stored.content === stored.template) {
      return "Choose different modifiers for content and templates.";
    }
    if (!isEditorUrl(stored.editorUrl)) {
      return "Enter a non-empty editor URL.";
    }
    return null;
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
        Number.isSafeInteger(entry.line) && entry.line > 0 &&
        Number.isSafeInteger(entry.column) && entry.column > 0,
    );
    return { root: source.root, page: source.page, template: source.template, site: source.site, entries };
  }

  function normalize(text) {
    return String(text).replace(/\s+/g, " ").trim();
  }

  // Only a unique whole scalar is evidence of content. Fragments, duplicate
  // values and absent matches must not manufacture a source location.
  function findContentEntry(source, candidates) {
    const entries = source.entries.map((entry) => ({ entry, text: normalize(entry.text) }));
    for (const candidate of candidates.map(normalize).filter((text) => text.length > 0)) {
      const matches = entries.filter(({ text }) => text === candidate);
      if (matches.length > 1) {
        return null;
      }
      if (matches.length === 1) {
        const { entry } = matches[0];
        return location(entry.file, entry.line, entry.column);
      }
    }
    return null;
  }

  // Render-time provenance disambiguates equal labels. Accept only locations
  // present in this page's YAML index, never an arbitrary element attribute.
  function contentLocation(source, attribute) {
    const match = /^(content\/.+):(\d+):(\d+)$/.exec(attribute || "");
    const entry = match && source.entries.find((entry) =>
      entry.file === match[1] && entry.line === Number(match[2]) && entry.column === Number(match[3]));
    return entry ? location(entry.file, entry.line, entry.column) : null;
  }

  function location(file, line, column) {
    return { file, line, column };
  }

  // Missing or invalid annotations are unavailable, not the page template.
  function templateLocation(attribute) {
    const match = /^(templates\/.+):(\d+):(\d+)$/.exec(attribute || "");
    if (!match) {
      return null;
    }
    const line = Number(match[2]);
    const column = Number(match[3]);
    return Number.isSafeInteger(line) && line > 0 && Number.isSafeInteger(column) && column > 0
      ? location(match[1], line, column)
      : null;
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
    if (settings.content === settings.template) {
      settings.content = DEFAULTS.content;
      settings.template = DEFAULTS.template;
    }
    if (stored && isEditorUrl(stored.editorUrl)) {
      settings.editorUrl = stored.editorUrl;
    }
    return settings;
  }

  return {
    DEFAULTS,
    MODIFIERS,
    readSource,
    normalize,
    findContentEntry,
    contentLocation,
    templateLocation,
    modifierAction,
    editorUrl,
    settingsFrom,
    isEditorUrl,
    validateSettings,
  };
});
