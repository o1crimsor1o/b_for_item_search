"use strict";

(() => {
  const { invoke } = window.__TAURI__.core;
  const byId = (id) => document.getElementById(id);
  const detect = byId("detect-config");
  const pick = byId("pick-config");
  const defaults = byId("config-defaults");
  const reviewButton = byId("config-preview");
  const path = byId("config-path");
  const status = byId("config-status");
  const fields = byId("config-fields");
  const editActions = byId("config-edit-actions");
  const review = byId("config-review");
  const options = new Map();
  let busy = false;

  function dirty() {
    return [...options.values()].some(({ input, field }) => input.checked !== field.value);
  }

  function updateButtons() {
    detect.disabled = busy;
    pick.disabled = busy;
    reviewButton.disabled = busy || !dirty();
    defaults.disabled = busy;
    fields.disabled = busy;
  }

  function show(document) {
    path.textContent = document.path;
    path.hidden = false;
    options.clear();
    for (const old of fields.querySelectorAll("label")) old.remove();
    for (const field of document.fields) {
      const label = window.document.createElement("label");
      const input = window.document.createElement("input");
      input.type = "checkbox";
      input.checked = field.value;
      input.addEventListener("change", () => {
        status.textContent = dirty() ? "Unsaved changes." : "No unsaved changes.";
        updateButtons();
      });
      label.append(input, field.label);
      fields.append(label);
      options.set(field.key, { field, input });
    }
    fields.hidden = false;
    editActions.hidden = false;
  }

  async function run(action) {
    if (busy) return;
    busy = true;
    updateButtons();
    try {
      await action();
    } catch (error) {
      status.textContent = String(error);
    } finally {
      busy = false;
      updateButtons();
    }
  }

  function open(manual) {
    run(async () => {
      if (dirty() && !window.confirm("Discard unsaved changes and open another configuration?")) return;
      const result = await invoke("open_better_inventory_config", { manual });
      if (!result) return;
      show(result);
      status.textContent = "Configuration loaded.";
    });
  }

  detect.addEventListener("click", () => open(false));
  pick.addEventListener("click", () => open(true));
  defaults.addEventListener("click", () => {
    for (const { field, input } of options.values()) input.checked = field.default;
    status.textContent = dirty() ? "Defaults ready to preview." : "The editable settings already use defaults.";
    updateButtons();
  });

  reviewButton.addEventListener("click", () => {
    run(async () => {
      const changes = Object.fromEntries([...options].map(([key, { input }]) => [key, input.checked]));
      const result = await invoke("preview_better_inventory_config", { changes });
      byId("config-before").textContent = result.before;
      byId("config-after").textContent = result.after;
      review.returnValue = "cancel";
      review.showModal();
      await new Promise(resolve => review.addEventListener("close", resolve, { once: true }));
      if (review.returnValue !== "apply") return;
      show(await invoke("apply_better_inventory_config", { id: result.id }));
      status.textContent = "Saved. A timestamped backup is beside the configuration file.";
    });
  });
})();
