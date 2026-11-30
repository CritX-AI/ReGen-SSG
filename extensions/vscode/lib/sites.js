"use strict";
// Discover ReGen site roots (directories containing regen.toml) in workspace folders.
const fs = require("node:fs");
const path = require("node:path");

const SKIPPED = new Set([".git", ".regen-dev", ".regen-previous", ".regen-stage", "dist", "node_modules", "review", "target"]);

// Breadth-first, bounded by depth; returns sorted, de-duplicated real paths.
function findSiteRoots(folders, maxDepth = 3, fileSystem = fs) {
  const roots = new Set();
  for (const folder of folders) {
    let level = [folder];
    for (let depth = 0; depth <= maxDepth && level.length > 0; depth += 1) {
      const next = [];
      for (const directory of level) {
        let entries;
        try {
          entries = fileSystem.readdirSync(directory, { withFileTypes: true });
        } catch (_) {
          continue;
        }
        for (const entry of entries) {
          if (entry.isFile() && entry.name === "regen.toml") {
            try {
              roots.add(fileSystem.realpathSync.native(directory));
            } catch (_) {
              // The directory may disappear while a workspace is scanned.
            }
          } else if (entry.isDirectory() && !SKIPPED.has(entry.name)) {
            next.push(path.join(directory, entry.name));
          }
        }
      }
      level = next;
    }
  }
  return [...roots].sort();
}

module.exports = { findSiteRoots };
