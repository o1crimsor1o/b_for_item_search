"use strict";

(() => {
  const { invoke } = window.__TAURI__.core;
  const byId = (id) => document.getElementById(id);
  const gameMod = byId("config-mod");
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
  let openedMod = gameMod.value;

  function dirty() {
    return [...options.values()].some(({ read, field }) => JSON.stringify(read()) !== JSON.stringify(field.value));
  }

  function updateButtons() {
    gameMod.disabled = busy;
    detect.disabled = busy;
    pick.disabled = busy;
    reviewButton.disabled = busy || !dirty();
    defaults.disabled = busy;
    fields.disabled = busy;
  }

  function changed() {
    status.textContent = dirty() ? "Unsaved changes." : "No unsaved changes.";
    updateButtons();
  }

  function mapControl(field, container) {
    const group = document.createElement("fieldset");
    const legend = document.createElement("legend");
    legend.textContent = field.label;
    const rows = document.createElement("div");
    const add = document.createElement("button");
    add.type = "button";
    add.className = "btn";
    add.textContent = "Add mapping";
    const entries = new Map();

    function append(key, value) {
      const row = document.createElement("div");
      row.className = "config-map-row";
      const label = document.createElement("label");
      const name = document.createElement("input");
      name.type = "text";
      name.value = key;
      name.addEventListener("input", changed);
      label.append("Mapping name", name);
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "btn";
      remove.textContent = "Remove mapping";
      remove.addEventListener("click", () => {
        entries.delete(row);
        row.remove();
        add.focus();
        changed();
      });
      row.append(label, remove);
      const entry = control({
        kind: field.kind === "listMap" ? "list" : "text",
        label: field.kind === "listMap" ? "Paths" : "Value",
      }, row);
      entry.write(value);
      rows.append(row);
      entries.set(row, { name, entry });
      return name;
    }

    add.addEventListener("click", () => {
      append("", field.kind === "listMap" ? [] : "").focus();
      changed();
    });
    group.append(legend, rows, add);
    container.append(group);
    return {
      read: () => Object.fromEntries([...entries.values()].map(({ name, entry }) => [name.value, entry.read()])),
      write: value => {
        rows.replaceChildren();
        entries.clear();
        for (const [key, entry] of Object.entries(value)) append(key, entry);
      },
      validate: () => {
        const names = [...entries.values()].map(({ name }) => name.value);
        if (names.some(name => !name.trim())) throw Error(`${field.label} needs a name for each mapping.`);
        if (new Set(names).size !== names.length) throw Error(`${field.label} contains duplicate mapping names.`);
      },
    };
  }

  function control(field, container) {
    if (field.kind === "textMap" || field.kind === "listMap") return mapControl(field, container);
    if (field.kind === "list") {
      const list = document.createElement("fieldset");
      const legend = document.createElement("legend");
      legend.textContent = field.label;
      const rows = document.createElement("div");
      const add = document.createElement("button");
      add.type = "button";
      add.className = "btn";
      add.textContent = "Add entry";
      function append(value) {
        const row = document.createElement("div");
        row.className = "config-list-row";
        const input = document.createElement("textarea");
        input.rows = 1;
        input.value = value;
        input.setAttribute("aria-label", field.label);
        input.addEventListener("input", changed);
        const remove = document.createElement("button");
        remove.type = "button";
        remove.className = "btn";
        remove.textContent = "Remove";
        remove.addEventListener("click", () => { row.remove(); add.focus(); changed(); });
        row.append(input, remove);
        rows.append(row);
        return input;
      }
      add.addEventListener("click", () => { append("").focus(); changed(); });
      list.append(legend, rows, add);
      container.append(list);
      return {
        read: () => [...rows.querySelectorAll("textarea")].map(input => input.value),
        write: values => { rows.replaceChildren(); values.forEach(append); },
      };
    }
    const label = document.createElement("label");
    const toggle = field.kind === "toggle";
    const input = document.createElement(toggle ? "input" : "textarea");
    if (toggle) input.type = "checkbox";
    else input.rows = 2;
    input.addEventListener("input", changed);
    label.append(toggle ? input : field.label, toggle ? field.label : input);
    container.append(label);
    return {
      read: () => toggle ? input.checked : input.value,
      write: value => { if (toggle) input.checked = value; else input.value = value; },
    };
  }

  function clearEditor() {
    options.clear();
    fields.querySelector(".config-controls")?.remove();
    path.hidden = true;
    fields.hidden = true;
    editActions.hidden = true;
  }

  function show(config) {
    clearEditor();
    path.textContent = config.path;
    path.hidden = false;
    const controls = document.createElement("div");
    controls.className = "config-controls";
    for (const field of config.fields) {
      const editor = control(field, controls);
      editor.write(field.value);
      options.set(field.key, { field, ...editor });
    }
    fields.append(controls);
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
      const result = await invoke("open_mod_config", { manual, gameMod: gameMod.value });
      if (!result) return;
      show(result);
      status.textContent = "Configuration loaded.";
    });
  }

  gameMod.addEventListener("change", () => {
    if (dirty() && !window.confirm("Discard unsaved changes and choose another mod?")) {
      gameMod.value = openedMod;
      return;
    }
    openedMod = gameMod.value;
    clearEditor();
    status.textContent = "Find or pick the configuration file for this mod.";
    updateButtons();
  });

  detect.addEventListener("click", () => open(false));
  pick.addEventListener("click", () => open(true));
  defaults.addEventListener("click", () => {
    for (const { field, write } of options.values()) if (field.default !== null) write(field.default);
    status.textContent = dirty() ? "Defaults ready to preview." : "The editable settings already use defaults.";
    updateButtons();
  });

  reviewButton.addEventListener("click", () => {
    run(async () => {
      for (const option of options.values()) option.validate?.();
      const changes = Object.fromEntries([...options].map(([key, { read }]) => [key, read()]));
      const result = await invoke("preview_mod_config", { changes });
      byId("config-before").textContent = result.before;
      byId("config-after").textContent = result.after;
      review.returnValue = "cancel";
      review.showModal();
      await new Promise(resolve => review.addEventListener("close", resolve, { once: true }));
      if (review.returnValue !== "apply") return;
      show(await invoke("apply_mod_config", { id: result.id }));
      status.textContent = "Saved. A timestamped backup is beside the configuration file.";
    });
  });
})();
