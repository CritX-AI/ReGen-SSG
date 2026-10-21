"use strict";
// VS Code integration for `regen dev`: lifecycle commands, status and a
// validating `vscode://critx.regen-ssg/open` handler for the browser extensions.
const vscode = require("vscode");
const { spawn } = require("node:child_process");
const { DevServer, devArguments, executableSetting } = require("./lib/lifecycle.js");
const { resolveOpenRequest } = require("./lib/open.js");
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

function activate(context) {
  const output = vscode.window.createOutputChannel("ReGen");
  const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
  const render = () => {
    const labels = { starting: "$(sync~spin) ReGen", serving: "$(globe) ReGen", stopping: "$(sync~spin) ReGen", failed: "$(error) ReGen", stopped: "$(debug-start) ReGen" };
    status.text = labels[server.status];
    status.tooltip = server.url ? "Serving " + server.url + " — click to stop" : "Start the ReGen dev server";
    status.command = server.status === "serving" ? "regen.stopDevServer" : "regen.startDevServer";
    status.show();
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

  context.subscriptions.push(
    output,
    status,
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
        let request;
        try {
          request = resolveOpenRequest(uri.query, knownSiteRoots());
        } catch (error) {
          vscode.window.showWarningMessage("ReGen refused to open a file: " + error.message);
          return;
        }
        const document = await vscode.workspace.openTextDocument(request.path);
        const line = Math.min(request.line, document.lineCount) - 1;
        const position = new vscode.Position(line, request.column - 1);
        await vscode.window.showTextDocument(document, { selection: new vscode.Range(position, position), preview: false });
      },
    }),
    { dispose: () => server.stop(0) },
  );
  render();
}

function deactivate() {}

module.exports = { activate, deactivate };
