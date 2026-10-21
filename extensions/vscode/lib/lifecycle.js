"use strict";
// Start, observe and stop one `regen dev` process. Process creation is injected
// so the controller can be tested without VS Code or a real executable.

// Executable paths come only from defaults or user/machine settings; workspace
// values could be supplied by an untrusted repository and are ignored.
function executableSetting(inspection) {
  if (!inspection) {
    return undefined;
  }
  return inspection.globalValue !== undefined ? inspection.globalValue : inspection.defaultValue;
}

function devArguments({ site, port, caddy, profile }) {
  return ["dev", "--site", site, "--port", String(port), "--caddy", caddy, "--profile", profile, "--control-stdin", "--json"];
}

class DevServer {
  constructor({
    spawn,
    platform = process.platform,
    killGroup = (pid) => process.kill(-pid, "SIGKILL"),
    onEvent = () => {},
    onExit = () => {},
    onLog = () => {},
  }) {
    this.spawn = spawn;
    this.killGroup = killGroup;
    this.platform = platform;
    this.onEvent = onEvent;
    this.onExit = onExit;
    this.onLog = onLog;
    this.child = null;
    this.status = "stopped";
    this.url = null;
  }

  start(executable, args, cwd) {
    if (this.child) {
      throw new Error("the ReGen dev server is already running");
    }
    this.status = "starting";
    this.url = null;
    // On POSIX the child leads its own process group so a forced stop reaches Caddy.
    const detached = this.platform !== "win32";
    const child = this.spawn(executable, args, { cwd, detached, stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
    this.child = child;
    let buffered = "";
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      buffered += chunk;
      const lines = buffered.split(/\r?\n/);
      buffered = lines.pop();
      for (const line of lines.filter((text) => text.trim() !== "")) {
        this.handle(line);
      }
    });
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (chunk) => this.onLog(chunk));
    child.on("error", (error) => {
      this.onLog(String(error.message) + "\n");
      this.finish(null);
    });
    child.on("exit", (code) => this.finish(code));
  }

  handle(line) {
    let event;
    try {
      event = JSON.parse(line);
    } catch (_) {
      this.onLog(line + "\n");
      return;
    }
    if (event.event === "serving") {
      this.status = "serving";
      this.url = event.url;
    } else if (event.event === "failed") {
      this.onLog(event.error + "\n");
    }
    this.onEvent(event);
  }

  finish(code) {
    if (!this.child) {
      return;
    }
    clearTimeout(this.killTimer);
    this.child = null;
    this.status = code === 0 ? "stopped" : "failed";
    this.url = null;
    this.onExit(code);
  }

  // Ask for a clean shutdown (regen stops Caddy), then force the process tree.
  stop(timeoutMs = 3000) {
    const child = this.child;
    if (!child) {
      return false;
    }
    this.status = "stopping";
    try {
      child.stdin.end("quit\n");
    } catch (_) {
      // A closed pipe means the process is already exiting.
    }
    this.killTimer = setTimeout(() => {
      if (this.child !== child) {
        return;
      }
      if (this.platform === "win32") {
        this.spawn("taskkill", ["/pid", String(child.pid), "/T", "/F"], { windowsHide: true });
      } else {
        this.killGroup(child.pid);
      }
    }, timeoutMs);
    return true;
  }
}

module.exports = { DevServer, devArguments, executableSetting };
