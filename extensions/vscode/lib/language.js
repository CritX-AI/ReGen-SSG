"use strict";

const { spawn } = require("node:child_process");
const { documentPosition, resolveContentDocument, resolveContentRequest } = require("./open.js");
const { executableSetting } = require("./lifecycle.js");

// Match the bounded UTF-8 text read used by the ReGen source tree. The helper
// output is independently bounded because a small YAML file can have many
// indexed container nodes.
const SOURCE_LIMIT_BYTES = 8 * 1024 * 1024;
const OUTPUT_LIMIT_BYTES = 8 * 1024 * 1024;
const SOURCE_MAP_TIMEOUT_MS = 10_000;
const NODE_KINDS = new Set(["scalar", "mapping", "sequence", "alias"]);

function messageOf(error) {
  return String(error && error.message || error);
}

function comparePoint(left, right) {
  return left.line - right.line || left.column - right.column;
}

function validPoint(point) {
  return point && Number.isInteger(point.line) && point.line >= 1 &&
    Number.isInteger(point.column) && point.column >= 1;
}

function typedPathEqual(left, right) {
  return left.length === right.length && left.every((part, index) =>
    typeof part === typeof right[index] && part === right[index]);
}

function validateSourceMap(result) {
  if (!result || typeof result !== "object" || result.format !== 1) {
    throw new Error("helper returned an unsupported source-map format");
  }
  if (!Array.isArray(result.languages) || !Array.isArray(result.nodes)) {
    throw new Error("helper returned an incomplete source map");
  }
  const languages = new Set();
  for (const language of result.languages) {
    if (!language || typeof language.code !== "string" || language.code === "" ||
        typeof language.name !== "string" || language.name === "" || languages.has(language.code)) {
      throw new Error("helper returned invalid configured languages");
    }
    languages.add(language.code);
  }
  const paths = new Set();
  for (const node of result.nodes) {
    if (!node || !Array.isArray(node.path) || !NODE_KINDS.has(node.kind) ||
        !validPoint(node.start) || !validPoint(node.value) || !validPoint(node.end) ||
        comparePoint(node.start, node.value) > 0 || comparePoint(node.value, node.end) > 0) {
      throw new Error("helper returned an invalid source-map node");
    }
    for (const part of node.path) {
      if (!(typeof part === "string" || (Number.isInteger(part) && part >= 0))) {
        throw new Error("helper returned an invalid typed node path");
      }
    }
    const key = JSON.stringify(node.path);
    if (paths.has(key)) {
      throw new Error("helper returned duplicate typed node paths");
    }
    paths.add(key);
  }
  return result;
}

function sourcePoint(document, position) {
  const line = Math.min(Math.max(Number(position && position.line) || 0, 0), document.lineCount - 1);
  const text = document.lineAt(line).text;
  const limit = Math.max(Number(position && position.character) || 0, 0);
  let units = 0;
  let column = 1;
  for (const codePoint of text) {
    if (units + codePoint.length > limit) {
      break;
    }
    units += codePoint.length;
    column += 1;
  }
  return { line: line + 1, column };
}

function contains(node, point) {
  return comparePoint(node.start, point) <= 0 && comparePoint(point, node.end) < 0;
}

function selectNode(nodes, point) {
  if (!validPoint(point)) {
    throw new Error("cursor position must use positive source-map coordinates");
  }
  let selected = null;
  for (const node of nodes) {
    if (node.path.length === 0 || !contains(node, point)) {
      continue;
    }
    if (!selected || node.path.length > selected.path.length) {
      selected = node;
    } else if (node.path.length === selected.path.length && !typedPathEqual(node.path, selected.path)) {
      throw new Error("cursor falls in ambiguous source-map ranges");
    }
  }
  // A caret immediately after a scalar still edits that element. Preserve
  // half-open ranges when a different field begins at the same position.
  let ending = null;
  for (const node of nodes) {
    if (node.path.length === 0 || (node.kind !== "scalar" && node.kind !== "alias") ||
        comparePoint(point, node.end) !== 0 ||
        (selected && !selected.path.every((part, index) => part === node.path[index]))) {
      continue;
    }
    if (!ending || node.path.length > ending.path.length) {
      ending = node;
    } else if (node.path.length === ending.path.length && !typedPathEqual(node.path, ending.path)) {
      throw new Error("cursor falls between ambiguous content elements");
    }
  }
  return ending || selected;
}

function findNodeByPath(nodes, targetPath) {
  return nodes.find((node) => typedPathEqual(node.path, targetPath)) || null;
}

function runSourceMap({ executable, site, text, spawnProcess = spawn, timeoutMs = SOURCE_MAP_TIMEOUT_MS, outputLimitBytes = OUTPUT_LIMIT_BYTES }) {
  if (typeof executable !== "string" || executable === "") {
    return Promise.reject(new Error("the configured ReGen executable is unavailable"));
  }
  if (typeof site !== "string" || site === "") {
    return Promise.reject(new Error("the ReGen site root is unavailable"));
  }
  if (typeof text !== "string") {
    return Promise.reject(new Error("the current YAML buffer is unavailable"));
  }
  if (Buffer.byteLength(text, "utf8") > SOURCE_LIMIT_BYTES) {
    return Promise.reject(new Error("the current YAML buffer exceeds the source-map input limit"));
  }
  return new Promise((resolve, reject) => {
    let child;
    let stdout = "";
    let stderr = "";
    let outputBytes = 0;
    let settled = false;
    let timer;
    const terminate = () => {
      if (child) {
        try {
          child.kill("SIGKILL");
        } catch (_) {
          // The helper may have exited between the bound check and kill.
        }
      }
    };
    const finish = (error, value) => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timer);
      if (error) {
        terminate();
        reject(error);
      } else {
        resolve(value);
      }
    };
    const append = (kind, chunk) => {
      if (settled) {
        return;
      }
      const value = chunk.toString();
      outputBytes += Buffer.byteLength(value, "utf8");
      if (outputBytes > outputLimitBytes) {
        finish(new Error("source-map helper output exceeded the output limit"));
        return;
      }
      if (kind === "stdout") {
        stdout += value;
      } else {
        stderr += value;
      }
    };
    try {
      child = spawnProcess(
        executable,
        ["source-map", "--site", site],
        { cwd: site, shell: false, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] },
      );
    } catch (error) {
      finish(new Error("could not start source-map helper: " + messageOf(error)));
      return;
    }
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdin.on("error", (error) => finish(new Error("could not send the current YAML buffer: " + messageOf(error))));
    child.stdout.on("error", (error) => finish(new Error("could not read source-map output: " + messageOf(error))));
    child.stderr.on("error", (error) => finish(new Error("could not read source-map diagnostics: " + messageOf(error))));
    child.stdout.on("data", (chunk) => append("stdout", chunk));
    child.stderr.on("data", (chunk) => append("stderr", chunk));
    child.once("error", (error) => finish(new Error("source-map helper failed: " + messageOf(error))));
    child.once("close", (code, signal) => {
      if (settled) {
        return;
      }
      if (code !== 0) {
        const details = stderr.trim();
        finish(new Error(details || `source-map helper exited with ${signal || "code " + code}`));
        return;
      }
      let parsed;
      try {
        parsed = JSON.parse(stdout);
      } catch (error) {
        finish(new Error("source-map helper returned invalid JSON: " + messageOf(error)));
        return;
      }
      let result;
      try {
        result = validateSourceMap(parsed);
      } catch (error) {
        finish(new Error("source-map helper returned an invalid source map: " + messageOf(error)));
        return;
      }
      finish(null, result);
    });
    timer = setTimeout(() => finish(new Error("source-map helper timed out")), timeoutMs);
    try {
      child.stdin.end(text, "utf8");
    } catch (error) {
      finish(new Error("could not send the current YAML buffer: " + messageOf(error)));
    }
  });
}

function captureEditor(vscode) {
  const editor = vscode.window.activeTextEditor;
  if (!editor || !editor.document) {
    throw new Error("open a local ReGen YAML content file first");
  }
  const document = editor.document;
  if (!document.uri || document.uri.scheme !== "file" || typeof document.uri.fsPath !== "string" ||
      document.languageId !== "yaml") {
    throw new Error("open a local ReGen YAML content file first");
  }
  const text = document.getText();
  return {
    editor,
    document,
    path: document.uri.fsPath,
    text,
    version: document.version,
    point: sourcePoint(document, editor.selection && editor.selection.active),
  };
}

function samePath(left, right) {
  if (typeof left !== "string" || typeof right !== "string") {
    return false;
  }
  return process.platform === "win32" ? left.toLowerCase() === right.toLowerCase() : left === right;
}

function activeEditorUnchanged(vscode, captured) {
  const editor = vscode.window.activeTextEditor;
  if (!editor || !editor.document || !editor.document.uri || editor.document.uri.scheme !== "file") {
    return false;
  }
  return samePath(editor.document.uri.fsPath, captured.path) &&
    editor.document.version === captured.version &&
    editor.document.getText() === captured.text;
}

function trustedRoots(vscode, knownSiteRoots) {
  if (!vscode.workspace.isTrusted) {
    throw new Error("the workspace is not trusted");
  }
  const roots = knownSiteRoots();
  if (!roots || roots.length === 0) {
    throw new Error("no known ReGen site root was found in the trusted workspace");
  }
  return roots;
}

function warning(vscode, text) {
  vscode.window.showWarningMessage("ReGen: " + text);
}

function operationError(message, code) {
  const error = new Error(message);
  error.languageOperationCode = code;
  return error;
}

function sourceStaleMessage(action) {
  return action === "switch"
    ? "the active YAML buffer changed; no editor was switched"
    : "the active YAML buffer changed; comparison stopped";
}

function counterpartStaleMessage(action, name) {
  return action === "switch"
    ? `the ${name} counterpart changed; no editor was switched`
    : `the ${name} counterpart changed; no comparison was opened`;
}

function languageItems(languages) {
  return languages.map((language) => ({
    label: language.name,
    description: language.code,
    language,
  }));
}

function operationDependencies(vscode, options = {}) {
  return {
    knownSiteRoots: options.knownSiteRoots,
    spawnProcess: options.spawnProcess || spawn,
    sourceMap: options.sourceMap || runSourceMap,
    resolveDocument: options.resolveDocument || resolveContentDocument,
    resolveTarget: options.resolveTarget || resolveContentRequest,
    executable: options.executable || (() => {
      const configuration = vscode.workspace.getConfiguration("regen");
      return executableSetting(configuration.inspect("executable"));
    }),
  };
}

async function prepareSource(vscode, options = {}, action = "switch") {
  const dependencies = operationDependencies(vscode, options);
  const captured = options.captured || captureEditor(vscode);
  const roots = trustedRoots(vscode, dependencies.knownSiteRoots);
  const source = dependencies.resolveDocument(captured.path, roots);
  if (!samePath(source.path, captured.path)) {
    throw operationError(sourceStaleMessage(action), "source-stale");
  }
  const configuredExecutable = dependencies.executable();
  let sourceIndex;
  try {
    sourceIndex = await dependencies.sourceMap({
      executable: configuredExecutable,
      site: source.root,
      text: captured.text,
      spawnProcess: dependencies.spawnProcess,
    });
    if (!sourceIndex || !Array.isArray(sourceIndex.languages) || !Array.isArray(sourceIndex.nodes)) {
      throw new Error("helper returned an incomplete source map");
    }
  } catch (error) {
    throw operationError("could not index the current YAML buffer: " + messageOf(error), "source-index");
  }
  const currentLanguage = sourceIndex.languages.find((language) => language && language.code === source.language);
  if (!currentLanguage) {
    throw operationError(`the content language ${source.language} is not configured for this site`, "source-language");
  }
  const choices = sourceIndex.languages.filter((language) => language && language.code !== source.language);
  if (choices.length === 0) {
    throw operationError("this site has no other configured content language", "source-language");
  }
  const node = selectNode(sourceIndex.nodes, captured.point);
  if (!node) {
    throw operationError("no indexed content element contains the cursor", "source-node");
  }
  return {
    ...dependencies,
    captured,
    configuredExecutable,
    currentLanguage,
    choices,
    node,
  };
}

async function prepareCounterpart(vscode, context, language, action) {
  const { captured, knownSiteRoots, resolveDocument, resolveTarget, sourceMap, spawnProcess, configuredExecutable } = context;
  const name = language.name;
  if (!activeEditorUnchanged(vscode, captured)) {
    throw operationError(sourceStaleMessage(action), "source-stale");
  }
  let rootsBeforeOpen;
  let sourceBeforeOpen;
  try {
    rootsBeforeOpen = trustedRoots(vscode, knownSiteRoots);
    sourceBeforeOpen = resolveDocument(captured.path, rootsBeforeOpen);
  } catch (error) {
    throw operationError(messageOf(error), "source-unavailable");
  }
  if (!samePath(sourceBeforeOpen.path, captured.path)) {
    throw operationError(sourceStaleMessage(action), "source-stale");
  }
  const targetRelativePath = ["content", language.code, sourceBeforeOpen.localePath].join("/");
  let target;
  try {
    target = resolveTarget(sourceBeforeOpen.root, targetRelativePath, rootsBeforeOpen);
  } catch (error) {
    throw operationError(`the ${name} counterpart is unavailable: ${messageOf(error)}`, "target-unavailable");
  }
  let targetDocument;
  try {
    targetDocument = await vscode.workspace.openTextDocument(target.path);
  } catch (error) {
    throw operationError(`the ${name} counterpart could not be opened: ${messageOf(error)}`, "target-open");
  }
  if (!targetDocument || !targetDocument.uri || targetDocument.uri.scheme !== "file" ||
      !samePath(targetDocument.uri.fsPath, target.path)) {
    throw operationError(`the ${name} counterpart changed while it was being opened`, "target-stale");
  }
  const targetText = targetDocument.getText();
  const targetVersion = targetDocument.version;
  let rootsBeforeTargetHelper;
  let sourceBeforeTargetHelper;
  let targetBeforeTargetHelper;
  try {
    rootsBeforeTargetHelper = trustedRoots(vscode, knownSiteRoots);
    sourceBeforeTargetHelper = resolveDocument(captured.path, rootsBeforeTargetHelper);
    targetBeforeTargetHelper = resolveTarget(
      sourceBeforeTargetHelper.root,
      targetRelativePath,
      rootsBeforeTargetHelper,
    );
  } catch (error) {
    throw operationError(messageOf(error), "source-unavailable");
  }
  if (!samePath(sourceBeforeTargetHelper.path, captured.path) ||
      !samePath(targetBeforeTargetHelper.path, target.path)) {
    throw operationError(`the ${name} counterpart changed while it was being opened`, "target-stale");
  }
  let targetIndex;
  try {
    targetIndex = await sourceMap({
      executable: configuredExecutable,
      site: sourceBeforeTargetHelper.root,
      text: targetText,
      spawnProcess,
    });
  } catch (error) {
    throw operationError(`could not index the ${name} counterpart: ${messageOf(error)}`, "target-index");
  }
  if (targetDocument.version !== targetVersion || targetDocument.getText() !== targetText) {
    throw operationError(counterpartStaleMessage(action, name), "target-stale");
  }
  if (!targetIndex || !Array.isArray(targetIndex.languages) || !Array.isArray(targetIndex.nodes)) {
    throw operationError(`could not index the ${name} counterpart: helper returned an incomplete source map`, "target-index");
  }
  if (!targetIndex.languages.some((candidate) => candidate && candidate.code === language.code)) {
    throw operationError(`the ${name} counterpart is not configured for this site`, "target-language");
  }
  const targetNode = findNodeByPath(targetIndex.nodes, context.node.path);
  if (!targetNode) {
    throw operationError(`the ${name} counterpart has no matching content element`, "target-node");
  }
  if (!activeEditorUnchanged(vscode, captured)) {
    throw operationError(sourceStaleMessage(action), "source-stale");
  }
  return {
    language,
    target,
    targetDocument,
    targetText,
    targetVersion,
    targetRelativePath,
    targetNode,
  };
}

function ensureCounterpartCurrent(vscode, context, counterpart, action) {
  const { captured, knownSiteRoots, resolveDocument, resolveTarget } = context;
  if (!activeEditorUnchanged(vscode, captured)) {
    throw operationError(sourceStaleMessage(action), "source-stale");
  }
  let roots;
  let source;
  try {
    roots = trustedRoots(vscode, knownSiteRoots);
    source = resolveDocument(captured.path, roots);
  } catch (error) {
    throw operationError(messageOf(error), "source-unavailable");
  }
  if (!samePath(source.path, captured.path)) {
    throw operationError(sourceStaleMessage(action), "source-stale");
  }
  let target;
  try {
    target = resolveTarget(source.root, counterpart.targetRelativePath, roots);
  } catch (error) {
    throw operationError(`the ${counterpart.language.name} counterpart became unavailable: ${messageOf(error)}`, "target-stale");
  }
  if (!samePath(target.path, counterpart.target.path) ||
      counterpart.targetDocument.version !== counterpart.targetVersion ||
      counterpart.targetDocument.getText() !== counterpart.targetText) {
    throw operationError(counterpartStaleMessage(action, counterpart.language.name), "target-stale");
  }
}

async function switchContentLanguage(vscode, options = {}) {
  try {
    const context = await prepareSource(vscode, options, "switch");
    const picked = await vscode.window.showQuickPick(
      languageItems(context.choices),
      {
        placeHolder: `Switch from ${context.currentLanguage.name} to another content language`,
        matchOnDescription: true,
      },
    );
    if (!picked) {
      return;
    }
    if (!activeEditorUnchanged(vscode, context.captured)) {
      warning(vscode, sourceStaleMessage("switch"));
      return;
    }
    const code = picked && picked.language && picked.language.code;
    const language = context.choices.find((candidate) => candidate.code === code);
    if (!language) {
      warning(vscode, "the selected content language is unavailable");
      return;
    }
    const counterpart = await prepareCounterpart(vscode, context, language, "switch");
    ensureCounterpartCurrent(vscode, context, counterpart, "switch");
    const point = documentPosition(
      counterpart.targetDocument,
      counterpart.targetNode.value.line,
      counterpart.targetNode.value.column,
    );
    const position = new vscode.Position(point.line, point.character);
    await vscode.window.showTextDocument(counterpart.targetDocument, {
      selection: new vscode.Range(position, position),
      preview: false,
    });
  } catch (error) {
    warning(vscode, messageOf(error));
  }
}

function numericViewColumn(value) {
  return Number.isInteger(value) && value >= 1 && value <= 9 ? value : null;
}

function visibleEditorForPath(vscode, filePath) {
  const editors = vscode.window.visibleTextEditors || [];
  return editors.find((editor) =>
    editor && editor.document && editor.document.uri &&
    samePath(editor.document.uri.fsPath, filePath)
  ) || null;
}

function usedViewColumns(vscode) {
  const used = new Set();
  const groups = vscode.window.tabGroups && vscode.window.tabGroups.all;
  if (Array.isArray(groups)) {
    for (const group of groups) {
      const column = numericViewColumn(group && group.viewColumn);
      if (column !== null) {
        used.add(column);
      }
    }
  }
  for (const editor of vscode.window.visibleTextEditors || []) {
    const column = numericViewColumn(editor && editor.viewColumn);
    if (column !== null) {
      used.add(column);
    }
  }
  return used;
}

function nextComparisonColumn(vscode, captured, used) {
  const sourceColumn = numericViewColumn(captured.editor && captured.editor.viewColumn) || 1;
  const candidates = [];
  for (let distance = 1; distance <= 9; distance += 1) {
    candidates.push(sourceColumn + distance, sourceColumn - distance);
  }
  for (let column = 1; column <= 9; column += 1) {
    candidates.push(column);
  }
  for (const candidate of candidates) {
    if (candidate >= 1 && candidate <= 9 && !used.has(candidate)) {
      return candidate;
    }
  }
  if (vscode.ViewColumn && vscode.ViewColumn.Beside !== undefined) {
    return vscode.ViewColumn.Beside;
  }
  return sourceColumn === 1 ? 2 : 1;
}

async function openComparisonTargets(vscode, context, counterparts) {
  const used = usedViewColumns(vscode);
  const targetColumns = new Set();
  for (const counterpart of counterparts) {
    try {
      ensureCounterpartCurrent(vscode, context, counterpart, "compare");
      const visible = visibleEditorForPath(vscode, counterpart.target.path);
      let column = numericViewColumn(visible && visible.viewColumn);
      if (column === null || targetColumns.has(column)) {
        column = nextComparisonColumn(vscode, context.captured, used);
      }
      const point = documentPosition(
        counterpart.targetDocument,
        counterpart.targetNode.value.line,
        counterpart.targetNode.value.column,
      );
      const position = new vscode.Position(point.line, point.character);
      const shown = await vscode.window.showTextDocument(counterpart.targetDocument, {
        viewColumn: column,
        preserveFocus: true,
        selection: new vscode.Range(position, position),
        preview: false,
      });
      const actualColumn = numericViewColumn(shown && shown.viewColumn);
      used.add(actualColumn === null ? column : actualColumn);
      targetColumns.add(actualColumn === null ? column : actualColumn);
    } catch (error) {
      warning(vscode, messageOf(error));
      if (error && error.languageOperationCode === "source-stale") {
        break;
      }
    }
  }
}

async function compareContentLanguages(vscode, options = {}) {
  try {
    const context = await prepareSource(vscode, options, "compare");
    const picked = await vscode.window.showQuickPick(
      languageItems(context.choices),
      {
        canPickMany: true,
        placeHolder: `Compare ${context.currentLanguage.name} with one or more content languages`,
        matchOnDescription: true,
      },
    );
    if (!picked || picked.length === 0) {
      return;
    }
    if (!activeEditorUnchanged(vscode, context.captured)) {
      warning(vscode, sourceStaleMessage("compare"));
      return;
    }
    const selected = Array.isArray(picked) ? picked : [picked];
    const counterparts = [];
    const seen = new Set();
    for (const item of selected) {
      const code = item && item.language && item.language.code;
      const language = context.choices.find((candidate) => candidate.code === code);
      if (!language || seen.has(language.code)) {
        if (!language) {
          warning(vscode, "the selected content language is unavailable");
        }
        continue;
      }
      seen.add(language.code);
      try {
        counterparts.push(await prepareCounterpart(vscode, context, language, "compare"));
      } catch (error) {
        warning(vscode, messageOf(error));
        if (error && error.languageOperationCode === "source-stale") {
          break;
        }
      }
    }
    if (counterparts.length > 0) {
      await openComparisonTargets(vscode, context, counterparts);
    }
  } catch (error) {
    warning(vscode, messageOf(error));
  }
}

async function contentLanguageActions(vscode, options = {}) {
  let captured;
  try {
    captured = options.captured || captureEditor(vscode);
    const picked = await vscode.window.showQuickPick(
      [
        {
          label: "Switch Content Language",
          description: "Open one configured counterpart and focus it",
          action: "switch",
        },
        {
          label: "Compare Content Languages",
          description: "Open one or more counterparts beside this source and keep it focused",
          action: "compare",
        },
      ],
      { placeHolder: "Choose a content language action", matchOnDescription: true },
    );
    if (!picked) {
      return;
    }
    const operationOptions = { ...options, captured };
    if (picked.action === "switch") {
      return switchContentLanguage(vscode, operationOptions);
    }
    if (picked.action === "compare") {
      return compareContentLanguages(vscode, operationOptions);
    }
  } catch (error) {
    warning(vscode, messageOf(error));
  }
}

function contentEditorInfo(vscode, knownSiteRoots) {
  if (!vscode.workspace.isTrusted) {
    return null;
  }
  const editor = vscode.window.activeTextEditor;
  if (!editor || !editor.document || !editor.document.uri || editor.document.uri.scheme !== "file" ||
      editor.document.languageId !== "yaml") {
    return null;
  }
  try {
    return resolveContentDocument(editor.document.uri.fsPath, knownSiteRoots());
  } catch (_) {
    return null;
  }
}

module.exports = {
  SOURCE_LIMIT_BYTES,
  OUTPUT_LIMIT_BYTES,
  SOURCE_MAP_TIMEOUT_MS,
  validateSourceMap,
  sourcePoint,
  selectNode,
  findNodeByPath,
  runSourceMap,
  switchContentLanguage,
  compareContentLanguages,
  contentLanguageActions,
  contentEditorInfo,
};
