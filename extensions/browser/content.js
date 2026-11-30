// Map modifier clicks on ReGen dev pages to content and template sources.
// Pages without the `regen-dev-source` block are left completely untouched.
(() => {
  "use strict";
  const resolve = globalThis.RegenResolve;
  if (!resolve || typeof resolve.readSource !== "function") {
    return;
  }
  const source = resolve.readSource(document);
  if (!source) {
    return;
  }

  let settings = resolve.settingsFrom(null);
  chrome.storage.sync.get(null).then(
    (stored) => { settings = resolve.settingsFrom(stored); },
    () => {},
  );
  chrome.storage.onChanged.addListener(() => {
    chrome.storage.sync.get(null).then((stored) => { settings = resolve.settingsFrom(stored); }, () => {});
  });

  const overlay = document.createElement("div");
  overlay.style.cssText =
    "position:fixed;z-index:2147483647;pointer-events:none;display:none;box-sizing:border-box;" +
    "border:2px solid #2f7de1;background:rgba(47,125,225,.08)";
  const label = document.createElement("span");
  label.style.cssText =
    "position:absolute;left:-2px;bottom:100%;padding:1px 6px;background:#1d4ed8;color:#fff;" +
    "font:12px/1.5 ui-monospace,monospace;white-space:nowrap";
  overlay.append(label);
  document.documentElement.append(overlay);

  // Generated spans can split a scalar into characters; prefer an exact authored parent.
  function candidates(event, element) {
    const texts = [];
    const authored = element.closest("[data-regen-template]");
    if (resolve.normalize(element.textContent || "") && authored && authored !== element) {
      const text = resolve.normalize(authored.textContent || "");
      if (text && source.entries.some((entry) => resolve.normalize(entry.text) === text)) {
        texts.push(text);
      }
    }
    const caret = document.caretPositionFromPoint
      ? document.caretPositionFromPoint(event.clientX, event.clientY)
      : document.caretRangeFromPoint && document.caretRangeFromPoint(event.clientX, event.clientY);
    const node = caret && (caret.offsetNode || caret.startContainer);
    if (node && node.nodeType === Node.TEXT_NODE && element.contains(node)) {
      texts.push(node.data);
    }
    texts.push(element.textContent || "");
    for (const name of ["alt", "title", "aria-label", "placeholder", "value", "href", "src"]) {
      if (element.hasAttribute(name)) {
        texts.push(element.getAttribute(name));
      }
    }
    return texts;
  }

  function target(event) {
    const action = resolve.modifierAction(event, settings);
    const candidate = event.target;
    const element = candidate && candidate.nodeType === Node.ELEMENT_NODE ? candidate : null;
    if (!action || !element || overlay.contains(element)) {
      return null;
    }
    if (action === "template") {
      const annotated = element.closest("[data-regen-template]");
      const attribute = annotated && annotated.getAttribute("data-regen-template");
      return { action, element: annotated || element, location: resolve.templateLocation(attribute) };
    }
    const authored = element.closest("[data-regen-template]");
    const binding = authored && authored.getAttribute("data-regen-content");
    // Generated text spans retain their authored element's binding; textless
    // graphics must not borrow a surrounding label's content source.
    if (binding !== null && authored && (authored === element || resolve.normalize(element.textContent || ""))) {
      return { action, element, location: resolve.contentLocation(source, binding) };
    }
    return { action, element, location: resolve.findContentEntry(source, candidates(event, element)) };
  }

  function show(found) {
    if (!found) {
      overlay.style.display = "none";
      return;
    }
    const box = found.element.getBoundingClientRect();
    Object.assign(overlay.style, {
      display: "block",
      borderColor: found.location ? "#2f7de1" : "#6b7280",
      backgroundColor: found.location ? "rgba(47,125,225,.08)" : "rgba(107,114,128,.08)",
      left: box.left + "px",
      top: box.top + "px",
      width: box.width + "px",
      height: box.height + "px",
    });
    label.style.backgroundColor = found.location ? "#1d4ed8" : "#4b5563";
    label.textContent = found.location
      ? found.location.file + ":" + found.location.line
      : (found.action === "content" ? "Content" : "Template") + " source unavailable";
  }

  addEventListener("mousemove", (event) => show(target(event)), true);
  addEventListener("keyup", () => show(null), true);
  addEventListener("blur", () => show(null));

  for (const type of ["mousedown", "mouseup", "click", "auxclick"]) {
    addEventListener(type, (event) => {
      const found = event.button === 0 && target(event);
      if (!found) {
        return;
      }
      // Suppress page handlers and browser link behavior (new tab, download).
      event.preventDefault();
      event.stopImmediatePropagation();
      if (type === "click" && found.location) {
        show(null);
        location.assign(resolve.editorUrl(settings.editorUrl, source.root, found.location));
      }
    }, true);
  }
})();
