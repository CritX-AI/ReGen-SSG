"use strict";
// VS Code-compatible integration for `regen dev`: lifecycle commands, status and
// a validating editor URI handler for the browser extensions.
const vscode = require("vscode");
const { spawn } = require("node:child_process");
const { DevServer, devArguments, executableSetting } = require("./lib/lifecycle.js");
const { resolveOpenRequest, documentPosition } = require("./lib/open.js");
const {
  switchContentLanguage,
  compareContentLanguages,
  contentLanguageActions,
  contentEditorInfo,
} = require("./lib/language.js");
const { findSiteRoots } = require("./lib/sites.js");

function knownSiteRoots() {
  if (!vscode.workspace.isTrusted) {
    return [];
  }
  const folders = (vscode.workspace.workspaceFolders || []).map((folder) => folder.uri.fsPath);
  return findSiteRoots(folders);
}

async function chooseSite() {
  const roots = knownSiteRoots();
  if (roots.length <= 1) {
    return roots[0];
  }
  return vscode.window.showQuickPick(roots, { placeHolder: "Select the ReGen site to serve" });
}

let activeServer = null;

function refreshLanguageAction(status) {
  const info = contentEditorInfo(vscode, knownSiteRoots);
  const visible = info !== null;
  void vscode.commands.executeCommand("setContext", "regen.contentLanguageSwitchable", visible);
  if (!status) {
    return;
  }
  if (!info) {
    status.hide();
    return;
  }
  status.text = `$(globe) ${info.language.toUpperCase()} · Content languages / Switch / Compare`;
  status.tooltip = "Content languages: switch or compare this content field";
  status.command = "regen.contentLanguageActions";
  status.show();
}

function activate(context) {
  const output = vscode.window.createOutputChannel("ReGen");
  const serverStatus = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
  const languageStatus = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 40);
  const render = () => {
    const labels = { starting: "$(sync~spin) ReGen", serving: "$(globe) ReGen", stopping: "$(sync~spin) ReGen", failed: "$(error) ReGen", stopped: "$(debug-start) ReGen" };
    serverStatus.text = labels[server.status];
    serverStatus.tooltip = server.url
      ? "Serving " + server.url + " — click to stop"
      : server.running
        ? server.status === "failed"
          ? "ReGen dev server failed — click to stop"
          : "ReGen dev server is starting — click to stop"
        : "Start the ReGen dev server";
    serverStatus.command = server.running ? "regen.stopDevServer" : "regen.startDevServer";
    serverStatus.show();
  };
  const server = new DevServer({
    spawn,
    onLog: (text) => output.append(text),
    onEvent: (event) => {
      if (event.event === "serving") {
        vscode.window.showInformationMessage("ReGen serves " + event.url, "Open in Browser").then((choice) => {
          if (choice) {
            vscode.env.openExternal(vscode.Uri.parse(event.url));
          }
        });
      } else if (event.event === "built") {
        output.appendLine("Build " + event.generation + ": " + event.pages + " pages");
      }
      render();
    },
    onExit: (code) => {
      output.appendLine("regen dev exited (" + code + ")");
      render();
    },
  });
  activeServer = server;

  context.subscriptions.push(
    output,
    serverStatus,
    languageStatus,
    vscode.commands.registerCommand("regen.startDevServer", async () => {
      const site = await chooseSite();
      if (!site) {
        vscode.window.showWarningMessage("No ReGen site (regen.toml) found in the trusted workspace.");
        return;
      }
      const config = vscode.workspace.getConfiguration("regen");
      const args = devArguments({
        site,
        port: config.get("port"),
        caddy: executableSetting(config.inspect("caddyExecutable")),
        profile: config.get("profile"),
      });
      const executable = executableSetting(config.inspect("executable"));
      output.appendLine("> " + executable + " " + args.join(" "));
      try {
        server.start(executable, args, site);
      } catch (error) {
        vscode.window.showWarningMessage(error.message);
      }
      render();
    }),
    vscode.commands.registerCommand("regen.stopDevServer", () => {
      server.stop();
      render();
    }),
    vscode.commands.registerCommand("regen.switchContentLanguage", () =>
      switchContentLanguage(vscode, { knownSiteRoots, spawnProcess: spawn }),
    ),
    vscode.commands.registerCommand("regen.compareContentLanguages", () =>
      compareContentLanguages(vscode, { knownSiteRoots, spawnProcess: spawn }),
    ),
    vscode.commands.registerCommand("regen.contentLanguageActions", () =>
      contentLanguageActions(vscode, { knownSiteRoots, spawnProcess: spawn }),
    ),
    vscode.window.onDidChangeActiveTextEditor(() => refreshLanguageAction(languageStatus)),
    vscode.workspace.onDidOpenTextDocument(() => refreshLanguageAction(languageStatus)),
    vscode.workspace.onDidGrantWorkspaceTrust(() => refreshLanguageAction(languageStatus)),
    vscode.workspace.onDidChangeWorkspaceFolders(() => refreshLanguageAction(languageStatus)),
    vscode.commands.registerCommand("regen.openInBrowser", () => {
      if (server.url) {
        vscode.env.openExternal(vscode.Uri.parse(server.url));
      } else {
        vscode.window.showWarningMessage("The ReGen dev server is not serving.");
      }
    }),
    vscode.window.registerUriHandler({
      async handleUri(uri) {
        if (uri.path !== "/open") {
          return;
        }
        try {
          const request = resolveOpenRequest(uri.query, knownSiteRoots());
          const document = await vscode.workspace.openTextDocument(request.path);
          const point = documentPosition(document, request.line, request.column);
          const position = new vscode.Position(point.line, point.character);
          await vscode.window.showTextDocument(document, {
            selection: new vscode.Range(position, position),
            preview: false,
          });
        } catch (error) {
          vscode.window.showWarningMessage("ReGen refused to open a file: " + String(error && error.message || error));
        }
      },
    }),
    { dispose: () => { server.stop(0); if (activeServer === server) activeServer = null; } },
  );
  render();
  refreshLanguageAction(languageStatus);
}

function deactivate() {
  if (activeServer) {
    activeServer.stop(0);
    activeServer = null;
  }
}

module.exports = { activate, deactivate };
