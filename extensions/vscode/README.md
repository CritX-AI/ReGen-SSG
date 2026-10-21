# ReGen for VS Code

Run `regen dev` from VS Code and open the content or template behind any element you click in the browser.

1. Install [ReGen](https://regen.critx.ai/) 1.3 or newer and [Caddy](https://caddyserver.com/docs/install), or point the machine-scoped settings `regen.executable` and `regen.caddyExecutable` at them.
2. Open a trusted workspace containing `regen.toml` and run **ReGen: Start Dev Server**.
3. Install the ReGen Dev Inspector browser extension, then Ctrl+Click text to open its YAML line or Alt+Click an element to open its template line.

The `vscode://critx.regen-ssg/open` handler only opens existing files below `content/` or `templates/` of a ReGen site found in your trusted workspace folders. See the [live editing guide](https://regen.critx.ai/guide/#live-editing).
