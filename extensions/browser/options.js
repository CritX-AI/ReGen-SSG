// Persist modifier and editor URL choices in synchronized extension storage.
(() => {
  "use strict";
  const resolve = globalThis.RegenResolve;
  const fields = ["content", "template", "editorUrl"];
  const status = document.getElementById("status");
  for (const name of ["content", "template"]) {
    const select = document.getElementById(name);
    for (const modifier of resolve.MODIFIERS) {
      select.append(new Option(modifier[0].toUpperCase() + modifier.slice(1) + "+Click", modifier));
    }
  }
  chrome.storage.sync.get(null).then((stored) => {
    const settings = resolve.settingsFrom(stored);
    for (const name of fields) {
      document.getElementById(name).value = settings[name];
    }
  });
  for (const name of fields) {
    document.getElementById(name).addEventListener("change", () => {
      const values = Object.fromEntries(fields.map((field) => [field, document.getElementById(field).value]));
      if (values.content === values.template) {
        status.textContent = "Choose different modifiers for content and templates.";
        return;
      }
      chrome.storage.sync.set(values).then(() => { status.textContent = "Saved."; });
    });
  }
})();
