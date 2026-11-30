"use strict";
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const { PassThrough } = require("node:stream");
const test = require("node:test");
const { DevServer, executableSetting } = require("../lib/lifecycle.js");

function fakeChild() {
  const child = new EventEmitter();
  child.pid = 4242;
  child.stdout = new PassThrough();
  child.stderr = new PassThrough();
  child.stdin = new PassThrough();
  child.written = "";
  child.stdin.on("data", (chunk) => { child.written += chunk; });
  return child;
}

function harness(platform = "win32") {
  const calls = [];
  const events = [];
  const logs = [];
  const exits = [];
  const killed = [];
  const children = [];
  const server = new DevServer({
    platform,
    spawn: (command, args, options) => {
      calls.push({ command, args, options });
      const child = fakeChild();
      children.push(child);
      return child;
    },
    killGroup: (pid) => killed.push(pid),
    onEvent: (event) => events.push(event),
    onLog: (text) => logs.push(text),
    onExit: (code) => exits.push(code),
  });
  return { server, calls, events, logs, exits, killed, children };
}

const tick = () => new Promise((resolve) => setImmediate(resolve));

test("executables ignore workspace-scoped values", () => {
  assert.equal(executableSetting({ defaultValue: "regen", workspaceValue: "evil", workspaceFolderValue: "evil" }), "regen");
  assert.equal(executableSetting({ defaultValue: "regen", globalValue: "C:/tools/regen.exe", workspaceValue: "evil" }), "C:/tools/regen.exe");
  assert.equal(executableSetting(undefined), undefined);
});

test("JSON events drive status; other output is logged", async () => {
  const { server, calls, events, logs, children } = harness("linux");
  server.start("regen", ["dev"], "/site");
  assert.equal(server.status, "starting");
  assert.deepEqual(calls[0].options.stdio, ["pipe", "pipe", "pipe"]);
  assert.equal(calls[0].options.detached, true);
  assert.throws(() => server.start("regen", ["dev"], "/site"), /already running/);
  const child = children[0];
  child.stdout.write('{"event":"built","generation":1,"pages":2}\r\n{"event":"serv');
  child.stdout.write('ing","url":"http://127.0.0.1:8000/"}\n\nplain text\n{"event":"failed","generation":2,"error":"bad yaml"}\n');
  child.stderr.write("caddy log\n");
  await tick();
  assert.deepEqual(events.map((event) => event.event), ["built", "serving", "failed"]);
  assert.equal(server.status, "serving");
  assert.equal(server.url, "http://127.0.0.1:8000/");
  assert.deepEqual(logs, ["plain text\n", "bad yaml\n", "caddy log\n"]);
});

test("an initial build failure is visible until a good build starts serving", async () => {
  const { server, children } = harness("linux");
  server.start("regen", ["dev"], "/site");
  children[0].stdout.write('{"event":"failed","generation":1,"error":"bad yaml"}\n');
  await tick();
  assert.equal(server.status, "failed");
  assert.equal(server.running, true);
  children[0].stdout.write('{"event":"built","generation":2,"pages":1}\n');
  await tick();
  assert.equal(server.status, "starting");
  children[0].stdout.write('{"event":"serving","url":"http://127.0.0.1:8000/"}\n');
  await tick();
  assert.equal(server.status, "serving");
});

test("stop requests quit and finishes on a clean exit", async () => {
  const { server, exits, killed, children } = harness("linux");
  assert.equal(server.stop(), false);
  server.start("regen", ["dev"], "/site");
  const child = children[0];
  assert.equal(server.stop(20), true);
  assert.equal(server.status, "stopping");
  await tick();
  assert.equal(child.written, "quit\n");
  child.emit("exit", 0);
  child.emit("exit", 0);
  await new Promise((resolve) => setTimeout(resolve, 40));
  assert.deepEqual(exits, [0]);
  assert.deepEqual(killed, []);
  assert.equal(server.status, "stopped");
  assert.equal(server.url, null);
});

test("a hung process is force-stopped as a tree", async () => {
  const linux = harness("linux");
  linux.server.start("regen", ["dev"], "/site");
  linux.server.stop(10);
  await new Promise((resolve) => setTimeout(resolve, 40));
  assert.deepEqual(linux.killed, [4242]);

  const windows = harness("win32");
  windows.server.start("regen", ["dev"], "D:\\site");
  assert.equal(windows.calls[0].options.detached, false);
  windows.server.stop(10);
  await new Promise((resolve) => setTimeout(resolve, 40));
  assert.deepEqual(windows.calls[1], { command: "taskkill", args: ["/pid", "4242", "/T", "/F"], options: { windowsHide: true } });
  windows.children[0].emit("exit", 1);
  assert.equal(windows.server.status, "failed");
});

test("spawn errors and closed pipes end the session", () => {
  const { server, logs, exits, children } = harness();
  server.start("missing-regen", [], "/site");
  children[0].emit("error", new Error("spawn missing-regen ENOENT"));
  assert.deepEqual(logs, ["spawn missing-regen ENOENT\n"]);
  assert.deepEqual(exits, [null]);
  assert.equal(server.status, "failed");

  server.start("regen", [], "/site");
  children[1].stdin.end = () => { throw new Error("EPIPE"); };
  assert.equal(server.stop(10), true);
  children[1].emit("close", 0);
  assert.equal(server.status, "stopped");
});

test("synchronous spawn failures reset the controller", () => {
  const logs = [];
  const exits = [];
  const server = new DevServer({
    spawn: () => { throw new Error("invalid executable"); },
    onLog: (text) => logs.push(text),
    onExit: (code) => exits.push(code),
  });
  assert.throws(() => server.start("missing-regen", [], "/site"), /invalid executable/);
  assert.equal(server.status, "failed");
  assert.equal(server.running, false);
  assert.deepEqual(logs, ["invalid executable\n"]);
  assert.deepEqual(exits, [null]);
});

test("zero-timeout stop forces the process tree during unload", () => {
  const linux = harness("linux");
  linux.server.start("regen", ["dev"], "/site");
  assert.equal(linux.server.stop(0), true);
  assert.deepEqual(linux.killed, [4242]);
});
