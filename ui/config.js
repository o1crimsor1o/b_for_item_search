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

  function differs({ read, field }) {
    return JSON.stringify(read()) !== JSON.stringify(field.value);
  }

  function dirty() {
    return [...options.values()].some(differs);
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
    const quantityMap = field.kind === "quantityMap";
    const listMap = field.kind === "listMap";
    const valueKind = quantityMap ? "integer" : listMap ? "list" : "text";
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
      label.append(quantityMap ? "Match pattern" : "Mapping name", name);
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
        kind: valueKind,
        label: quantityMap ? "Quantity" : listMap ? "Paths" : "Value",
        minimum: quantityMap ? 1 : null,
        maximum: quantityMap ? 255 : null,
      }, row);
      entry.write(value);
      rows.append(row);
      entries.set(row, { name, entry });
      return name;
    }

    add.addEventListener("click", () => {
      append("", quantityMap ? 1 : listMap ? [] : "").focus();
      changed();
    });
    group.append(legend, rows, add);
    container.append(group);
    return {
      read: () => {
        const pairs = [...entries.values()].map(({ name, entry }) => [name.value, entry.read()]);
        return quantityMap ? pairs : Object.fromEntries(pairs);
      },
      write: value => {
        rows.replaceChildren();
        entries.clear();
        for (const [key, entry] of (quantityMap ? value : Object.entries(value))) append(key, entry);
      },
      validate: () => {
        const names = [...entries.values()].map(({ name }) => name.value);
        if (names.some(name => !name.trim())) throw Error(`${field.label} needs a name for each mapping.`);
        if (new Set(names).size !== names.length) throw Error(`${field.label} contains duplicate mapping names.`);
        for (const { name, entry } of entries.values()) {
          if (quantityMap) {
            try { new RegExp(name.value, "i"); }
            catch { throw Error(`Invalid match pattern in ${field.label}: ${name.value}`); }
          }
          entry.validate?.();
        }
      },
    };
  }

  function control(field, container) {
    if (["textMap", "listMap", "quantityMap"].includes(field.kind)) return mapControl(field, container);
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
    const numeric = ["integer", "number"].includes(field.kind);
    const alignment = field.kind === "alignment";
    const color = field.kind === "color";
    const input = document.createElement(alignment ? "select" : toggle || numeric || color ? "input" : "textarea");
    let originalColor;
    if (alignment) {
      for (const value of ["left", "center", "right"]) input.append(new Option(value, value));
    }
    if (color) input.placeholder = "0xRRGGBB";
    if (toggle) input.type = "checkbox";
    else if (numeric) {
      input.type = "number";
      input.step = field.kind === "number" ? "any" : "1";
      if (field.minimum != null) input.min = field.minimum;
      if (field.maximum != null) input.max = field.maximum;
      input.required = true;
    } else if (!alignment && !color) input.rows = 2;
    input.addEventListener("input", changed);
    label.append(toggle ? input : field.label, toggle ? field.label : input);
    container.append(label);
    return {
      read: () => {
        if (toggle) return input.checked;
        if (numeric) return input.valueAsNumber;
        return color && input.value === String(originalColor) ? originalColor : input.value;
      },
      validate: () => {
        if (numeric && !input.validity.valid) throw Error(`Enter a valid number for ${field.label}.`);
        if (color && (!/^(?:0x[0-9a-f]{1,6}|[0-9]+)$/i.test(input.value) || Number(input.value) > 0xffffff)) {
          throw Error(`Enter an RGB color for ${field.label}, such as 0xf4ca5b.`);
        }
      },
      write: value => {
        if (toggle) input.checked = value;
        else input.value = value;
        if (color) originalColor = value;
      },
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
    const groups = new Map();
    for (const field of config.fields) {
      if (field.group && !groups.has(field.group)) {
        const group = document.createElement("details");
        const summary = document.createElement("summary");
        summary.textContent = field.group;
        group.append(summary);
        controls.append(group);
        groups.set(field.group, group);
      }
      const editor = control(field, groups.get(field.group) ?? controls);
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
      const changes = Object.fromEntries(
        [...options].filter(([, option]) => differs(option)).map(([key, { read }]) => [key, read()]),
      );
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
