# ReGen for VS Code and VSCodium

Run `regen dev` from VS Code or VSCodium and open the content or template behind any element you click in the browser.

1. Install [ReGen](https://regen.critx.ai/legacy/) 1.3 (`regen-ssg`) and [Caddy](https://caddyserver.com/docs/install), or point the machine-scoped settings `regen.executable` and `regen.caddyExecutable` at them.
2. Open a trusted workspace containing `regen.toml` and run **ReGen: Start Dev Server**.
3. Install the ReGen Dev Inspector browser extension, then Ctrl+Click text to open its YAML line or Alt+Click an element to open its template line.

To navigate to the same content element in another language, open `content/<language>/site.yaml` or `content/<language>/pages/**/*.yaml` and place the cursor on the element. Click the labeled **Content languages / Switch / Compare** status-bar control:

- **Switch Content Language** opens one counterpart in the current editor group.
- **Compare Content Languages** opens your selected languages in editable side-by-side groups, retaining focus on the source. Repeating the action reuses visible counterpart groups. Standard editor layout controls can arrange the groups vertically instead.

Both commands also appear in the Command Palette, editor title and editor context menu. Choose languages by configured name and code. ReGen matches the exact typed mapping/sequence path and selects each counterpart's value, using current unsaved buffers. It never saves, translates or creates files, and does not synchronize cursors automatically.

Mapping keys must correspond exactly; list items correspond by numeric index, not translated text or an inferred ID. Reordered lists need matching structure before switching or comparing. Templates are shared rather than language-specific, so these actions are limited to localized YAML content.

Language actions require a ReGen executable with the read-only `source-map` command and its built-in YAML parser. Missing counterparts, invalid YAML, unsupported files and helper failures produce warnings, not unrelated jumps. Cancelling the language picker leaves the editor unchanged. The helper does not run when the extension activates, when an editor merely gains focus, or when a browser URI is handled.

The `vscode://critx.regen-ssg/open` handler only opens existing files below `content/` or `templates/` of a ReGen site found in your trusted workspace folders. See the [live editing guide](https://regen.critx.ai/legacy/guide/#live-editing).

VSCodium uses the `vscodium://` URI scheme instead of `vscode://`; set the browser inspector's Editor URL to the same `vscodium://critx.regen-ssg/open?...` path when using VSCodium.
