"use strict";
// Validate `vscode://critx.regen-ssg/open` requests before any file is opened.
//
// URIs can come from any web page, so their contents only *select* among site
// roots discovered from trusted workspace folders. This module only reads file
// metadata; it never opens, writes or executes anything.
const fs = require("node:fs");
const path = require("node:path");

const AREAS = ["content", "templates"];

function samePath(left, right) {
  return process.platform === "win32" ? left.toLowerCase() === right.toLowerCase() : left === right;
}

function inside(parent, child) {
  const relative = path.relative(parent, child);
  return relative !== "" && !relative.startsWith("..") && !path.isAbsolute(relative);
}

function position(value) {
  if (value === null || value === "") {
    return 1;
  }
  const number = Number(value);
  if (!Number.isInteger(number) || number < 1) {
    throw new Error("line and column must be positive integers");
  }
  return number;
}

// Convert source-map character columns (Unicode scalar values) to VS Code's
// UTF-16 character offsets, clamping stale positions to the current document.
function documentPosition(document, line, column) {
  const row = Math.min(Math.max(line, 1), document.lineCount) - 1;
  const sourceColumn = Math.max(column, 1) - 1;
  const text = document.lineAt(row).text;
  let scalar = 0;
  let character = 0;
  for (const codePoint of text) {
    if (scalar >= sourceColumn) {
      break;
    }
    scalar += 1;
    character += codePoint.length;
  }
  return { line: row, character };
}

// Returns `{ path, line, column }` or throws an Error naming the rejected input.
function resolveOpenRequest(query, knownRoots, fileSystem = fs) {
  const parameters = new URLSearchParams(query);
  const requestedRoot = parameters.get("root");
  const file = parameters.get("file");
  if (!requestedRoot || !file) {
    throw new Error("root and file are required");
  }
  let realRoot;
  try {
    realRoot = fileSystem.realpathSync.native(requestedRoot);
  } catch (_) {
    throw new Error("unknown ReGen site root");
  }
  const root = knownRoots.find((known) => samePath(known, realRoot));
  if (!root) {
    throw new Error("unknown ReGen site root");
  }
  const segments = file.split("/");
  if (
    file.includes("\\") || path.isAbsolute(file) || /^[A-Za-z]:/.test(file) ||
    segments.some((segment) => segment === "" || segment === "." || segment === "..") ||
    !AREAS.includes(segments[0]) || segments.length < 2
  ) {
    throw new Error("file must be a relative path below content/ or templates/");
  }
  let area;
  let target;
  try {
    area = fileSystem.realpathSync.native(path.join(root, segments[0]));
    target = fileSystem.realpathSync.native(path.join(root, ...segments));
  } catch (_) {
    throw new Error("file does not exist");
  }
  if (!inside(root, area) || !inside(area, target)) {
    throw new Error("file resolves outside the site's " + segments[0] + "/ directory");
  }
  if (!fileSystem.statSync(target).isFile()) {
    throw new Error("file is not a regular file");
  }
  return { path: target, line: position(parameters.get("line")), column: position(parameters.get("column")) };
}

function contentPathInfo(relativePath) {
  const segments = relativePath.split("/");
  if (
    segments.length < 3 ||
    segments.some((segment) => segment === "" || segment === "." || segment === "..") ||
    segments[0] !== "content" ||
    segments[1] === ""
  ) {
    throw new Error("file must be a ReGen YAML content file");
  }
  const localePath = segments.slice(2);
  const isSite = localePath.length === 1 && localePath[0] === "site.yaml";
  const isPage = localePath.length >= 2 && localePath[0] === "pages" &&
    localePath[localePath.length - 1].endsWith(".yaml");
  if (!isSite && !isPage) {
    throw new Error("file must be content/<language>/site.yaml or content/<language>/pages/**/*.yaml");
  }
  return { language: segments[1], localePath: localePath.join("/") };
}

function resolveContentRequest(root, relativePath, knownRoots, fileSystem = fs) {
  const info = contentPathInfo(relativePath);
  const request = resolveOpenRequest(
    new URLSearchParams({ root, file: relativePath }).toString(),
    knownRoots,
    fileSystem,
  );
  const lexical = path.resolve(root, ...relativePath.split("/"));
  if (!samePath(request.path, lexical)) {
    throw new Error("symlinked ReGen content files are not allowed");
  }
  return { root, path: request.path, relativePath, language: info.language, localePath: info.localePath };
}

function resolveContentDocument(filePath, knownRoots, fileSystem = fs) {
  let rejected;
  for (const root of knownRoots) {
    const relative = path.relative(root, filePath);
    if (relative === "" || relative.startsWith("..") || path.isAbsolute(relative)) {
      continue;
    }
    const relativePath = relative.split(path.sep).join("/");
    try {
      return resolveContentRequest(root, relativePath, knownRoots, fileSystem);
    } catch (error) {
      rejected = error;
    }
  }
  throw rejected || new Error("file is not a local ReGen YAML content file");
}

module.exports = { resolveOpenRequest, documentPosition, resolveContentDocument, resolveContentRequest, contentPathInfo };
