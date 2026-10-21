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

module.exports = { resolveOpenRequest };
