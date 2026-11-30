#!/usr/bin/env python3
"""Exercise `regen dev` with a real Caddy: serve, reload, failure state and shutdown."""

import argparse
import json
from pathlib import Path
import queue
import shutil
import socket
import subprocess
import tempfile
import threading
import time
import urllib.request

GENERATED = {"dist", "review", ".regen-dev", ".regen-stage", ".regen-previous"}


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def listening(port):
    with socket.socket() as probe:
        probe.settimeout(0.5)
        return probe.connect_ex(("127.0.0.1", port)) == 0


def fetch(url):
    with urllib.request.urlopen(url, timeout=10) as response:
        return response.status, response.headers, response.read().decode("utf-8")


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def replace(site, path, text):
    """Replace a watched input with one rename; `regen dev` must not read it half written."""
    staged = site / ".regen-smoke-replacement"
    staged.write_text(text, encoding="utf-8")
    staged.replace(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path, help="regen executable under test")
    parser.add_argument("--caddy", required=True, type=Path, help="Caddy 2 executable")
    parser.add_argument("--site", default=Path("examples/minimal"), type=Path)
    arguments = parser.parse_args()
    port = free_port()
    with tempfile.TemporaryDirectory(prefix="regen-dev-smoke-") as temporary:
        site = Path(temporary).resolve() / "site"
        shutil.copytree(arguments.site, site, ignore=lambda _, names: [name for name in names if name in GENERATED])
        command = [str(arguments.binary), "dev", "--site", str(site), "--port", str(port),
                   "--caddy", str(arguments.caddy), "--control-stdin", "--json"]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")
        events = queue.Queue()
        threading.Thread(target=lambda: [events.put(json.loads(line)) for line in process.stdout], daemon=True).start()

        def event():
            return events.get(timeout=60)

        base = f"http://127.0.0.1:{port}"
        observations = {}
        try:
            require(event() == {"event": "built", "generation": 1, "pages": 2}, "first build")
            require(event() == {"event": "serving", "url": base + "/"}, "serving event")
            status, headers, home = fetch(base + "/")
            require(status == 200 and headers["Cache-Control"] == "no-store", "home page headers")
            require('data-regen-template="templates/page.html:' in home, "template annotation")
            require('id="regen-dev-source"' in home and '"page":"content/en/pages/index.yaml"' in home, "source block")
            require(f'href="{base}/de/"' in home, "loopback base URL in alternates")
            require(fetch(base + "/de/")[0] == 200, "German page")
            require("/__regen/state.json" in fetch(base + "/__regen/client.js")[2], "reload client")
            require(json.loads(fetch(base + "/__regen/state.json")[2]) == {"format": 1, "generation": 1, "ok": True, "error": None}, "state 1")
            require(not listening(2019), "Caddy admin endpoint must be disabled")
            observations["served"] = True

            page = site / "content" / "en" / "pages" / "index.yaml"
            original = page.read_text(encoding="utf-8")
            replace(site, page, original.replace("Is quiet now,", "Is very quiet now,"))
            require(event() == {"event": "built", "generation": 2, "pages": 2}, "rebuild event")
            require("Is very quiet now," in fetch(base + "/")[2], "rebuilt page served")
            require(json.loads(fetch(base + "/__regen/state.json")[2])["generation"] == 2, "state 2")
            observations["reloaded"] = True

            replace(site, page, "title: [\n")
            failed = event()
            require(failed["event"] == "failed" and failed["generation"] == 3, "failure event")
            state = json.loads(fetch(base + "/__regen/state.json")[2])
            require(state["ok"] is False and "index.yaml" in state["error"], "error state")
            require("Is very quiet now," in fetch(base + "/")[2], "last good output still served")
            observations["error_state"] = True

            process.stdin.write("quit\n")
            process.stdin.flush()
            require(process.wait(timeout=30) == 0, "clean exit")
            deadline = time.monotonic() + 10
            while listening(port) and time.monotonic() < deadline:
                time.sleep(0.1)
            require(not listening(port), "Caddy stopped with regen dev")
            observations["stopped"] = True
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
    caddy = subprocess.run([str(arguments.caddy), "version"], capture_output=True, text=True, check=True).stdout.strip()
    print(json.dumps({"caddy": caddy, "port": port, **observations}, sort_keys=True))


if __name__ == "__main__":
    main()
