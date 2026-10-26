// Persist modifier and editor URL choices in synchronized extension storage.
(() => {
  "use strict";
  const resolve = globalThis.RegenResolve;
  const fields = ["content", "template", "editorUrl"];
  const status = document.getElementById("status");

  function readValues() {
    return Object.fromEntries(fields.map((field) => [field, document.getElementById(field).value]));
  }

  function showStatus(message) {
    status.textContent = message;
  }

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
  }, () => {
    showStatus("Could not load saved settings; using defaults.");
  });

  function save() {
    const values = readValues();
    const error = resolve.validateSettings(values);
    if (error) {
      showStatus(error);
      return;
    }
    chrome.storage.sync.set(values).then(() => {
      showStatus("Saved.");
    }, () => {
      showStatus("Could not save settings.");
    });
  }

  for (const name of fields) {
    document.getElementById(name).addEventListener("change", save);
  }
})();
