"use strict";

// Dump contents are untrusted game data: render them only with textContent, never innerHTML.

const { invoke } = window.__TAURI__.core;

const TYPE_LABELS = {
  WEAPON: "Weapon",
  ARMOR: "Armor",
  APPAREL: "Apparel",
  FOOD_WATER: "Food & water",
  AID: "Aid",
  NOTES: "Notes & plans",
  MISC: "Misc",
  MODS: "Mods",
  AMMO: "Ammo",
  HOLO: "Holotapes",
  JUNK: "Junk",
  OTHER: "Other",
};

const state = {
  folder: null,
  data: null,
  loading: false,
  location: "both",
  sort: { key: "name", dir: 1 },
};

const el = {
  folderPath: document.getElementById("folder-path"),
  choose: document.getElementById("choose-folder"),
  refresh: document.getElementById("refresh"),
  search: document.getElementById("search"),
  typeFilter: document.getElementById("type-filter"),
  locationButtons: document.querySelectorAll(".segmented button"),
  sharedOnly: document.getElementById("shared-only"),
  legendaryOnly: document.getElementById("legendary-only"),
  warnings: document.getElementById("warnings"),
  characters: document.getElementById("characters"),
  itemCount: document.getElementById("item-count"),
  empty: document.getElementById("empty"),
  table: document.getElementById("items"),
  head: document.getElementById("items-head"),
  body: document.getElementById("items-body"),
  help: document.getElementById("help"),
  openHelp: document.getElementById("open-help"),
  closeHelp: document.getElementById("close-help"),
};

let savedView = {};
try {
  savedView = JSON.parse(localStorage.getItem("inventory-view") ?? "{}") ?? {};
} catch {
  // The comparison still works when the webview cannot persist preferences.
}
el.search.value = typeof savedView.search === "string" ? savedView.search : "";
el.sharedOnly.checked = savedView.sharedOnly === true;
el.legendaryOnly.checked = savedView.legendaryOnly === true;
if (["both", "inventory", "stash"].includes(savedView.location)) state.location = savedView.location;
for (const button of el.locationButtons) {
  button.setAttribute("aria-checked", String(button.dataset.location === state.location));
}
if (typeof savedView.sort?.key === "string" && [1, -1].includes(savedView.sort.dir)) {
  state.sort = savedView.sort;
}

function rememberView() {
  savedView = {
    search: el.search.value,
    type: el.typeFilter.value,
    sharedOnly: el.sharedOnly.checked,
    legendaryOnly: el.legendaryOnly.checked,
    location: state.location,
    sort: state.sort,
    animate: document.getElementById("animate-refresh").checked,
  };
  try {
    localStorage.setItem("inventory-view", JSON.stringify(savedView));
  } catch {
    // Storage is optional.
  }
}

function make(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function countIn(holding) {
  if (!holding) return 0;
  if (state.location === "inventory") return holding.inventory;
  if (state.location === "stash") return holding.stash;
  return holding.inventory + holding.stash;
}

function rowTotal(item) {
  return state.data.characters.reduce((sum, c) => sum + countIn(item.holdings[c.name]), 0);
}

function relativeTime(unixMs) {
  if (unixMs == null) return "update time unknown";
  const minutes = Math.round((Date.now() - unixMs) / 60000);
  if (minutes < 1) return "updated just now";
  if (minutes < 60) return `updated ${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `updated ${hours} h ago`;
  return `updated ${Math.round(hours / 24)} days ago`;
}

// ---------------------------------------------------------------- loading

async function chooseFolder() {
  try {
    const folder = await invoke("pick_folder");
    if (folder) {
      state.folder = folder;
      showFolder();
      await load();
    }
  } catch (err) {
    showMessage(String(err), true);
  }
}

async function load() {
  if (!state.folder || state.loading) return;
  state.loading = true;
  el.refresh.disabled = true;
  try {
    state.data = await invoke("load_inventory");
    populateTypeFilter();
    render();
  } catch (err) {
    state.data = null;
    renderWarnings([]);
    el.characters.replaceChildren();
    el.table.hidden = true;
    el.itemCount.textContent = "";
    showMessage(String(err), true);
  } finally {
    state.loading = false;
    el.refresh.disabled = !state.folder;
  }
}

function showFolder() {
  // LRM marks keep the path's slashes in place inside the right-to-left box used for start-truncation.
  el.folderPath.textContent = state.folder ? `‎${state.folder}‎` : "No folder chosen";
  el.folderPath.title = state.folder ?? "";
  el.refresh.disabled = !state.folder;
}

// ---------------------------------------------------------------- rendering

function showMessage(text, isError, withButton) {
  el.empty.replaceChildren();
  el.empty.classList.toggle("error", Boolean(isError));
  if (!text) return;
  el.empty.append(make("p", null, text));
  if (withButton) {
    const button = make("button", "btn btn-primary", "Choose folder");
    button.type = "button";
    button.addEventListener("click", chooseFolder);
    el.empty.append(button);
  }
}

function populateTypeFilter() {
  const current = savedView.type ?? el.typeFilter.value;
  const present = [...new Set(state.data.items.map((item) => item.itemType))];
  present.sort((a, b) => (TYPE_LABELS[a] ?? a).localeCompare(TYPE_LABELS[b] ?? b));
  const options = [new Option("All types", "")];
  for (const type of present) options.push(new Option(TYPE_LABELS[type] ?? type, type));
  el.typeFilter.replaceChildren(...options);
  el.typeFilter.value = present.includes(current) ? current : "";
}

function renderWarnings(warnings) {
  el.warnings.replaceChildren();
  el.warnings.hidden = warnings.length === 0;
  if (!warnings.length) return;
  el.warnings.append(make("span", null, `${warnings.length} file${warnings.length === 1 ? " was" : "s were"} skipped`));
  const list = make("ul");
  for (const warning of warnings) list.append(make("li", null, warning));
  el.warnings.append(list);
}

function renderCharacters() {
  const items = state.data.characters.map((c) => {
    const li = make("li", "character");
    li.title = c.file;
    li.append(
      make("span", "character-name", c.name),
      make("span", "character-level", c.level != null ? `Lv ${c.level}` : ""),
      make("span", "character-updated", relativeTime(c.updatedUnixMs)),
    );
    return li;
  });
  el.characters.replaceChildren(...items);
}

function visibleItems() {
  const query = el.search.value.trim().toLowerCase();
  const type = el.typeFilter.value;
  const sharedOnly = el.sharedOnly.checked;
  const legendaryOnly = el.legendaryOnly.checked;
  const characters = state.data.characters;

  const rows = state.data.items.filter((item) => {
    if (type && item.itemType !== type) return false;
    if (legendaryOnly && !item.legendary) return false;
    if (query) {
      const haystack = [item.name, ...item.effects].join("\n").toLowerCase();
      if (!haystack.includes(query)) return false;
    }
    const holders = characters.filter((c) => countIn(item.holdings[c.name]) > 0).length;
    if (holders === 0) return false;
    if (sharedOnly && holders < 2) return false;
    return true;
  });

  const { key, dir } = state.sort;
  const valueOf = (item) => {
    if (key === "name") return item.name.toLowerCase();
    if (key === "type") return (TYPE_LABELS[item.itemType] ?? item.itemType).toLowerCase();
    if (key === "total") return rowTotal(item);
    return countIn(item.holdings[key]);
  };
  rows.sort((a, b) => {
    const va = valueOf(a);
    const vb = valueOf(b);
    const cmp = typeof va === "number" ? va - vb : va.localeCompare(vb);
    return cmp * dir || a.name.localeCompare(b.name);
  });
  return rows;
}

function headerCell(label, key, numeric) {
  const th = make("th", numeric ? "num" : null);
  th.scope = "col";
  if (state.sort.key === key) th.setAttribute("aria-sort", state.sort.dir === 1 ? "ascending" : "descending");
  const button = make("button", null, label);
  button.type = "button";
  button.addEventListener("click", () => {
    if (state.sort.key === key) {
      state.sort.dir = -state.sort.dir;
    } else {
      state.sort = { key, dir: numeric ? -1 : 1 };
    }
    rememberView();
    renderTable();
  });
  th.append(button);
  return th;
}

function countCell(holding) {
  const td = make("td", "num");
  const count = countIn(holding);
  td.append(make("span", count ? "count" : "count zero", count ? count.toLocaleString() : "–"));
  if (state.location === "both" && holding && holding.inventory && holding.stash) {
    td.append(make("span", "split", `${holding.inventory} inv · ${holding.stash} stash`));
  }
  return td;
}

function itemRow(item) {
  const tr = make("tr");

  const nameCell = make("td");
  nameCell.append(make("span", "item-name", item.name));
  if (item.legendary) {
    const stars = item.stars ?? 0;
    if (stars > 0) {
      const starSpan = make("span", "stars", "★".repeat(stars));
      starSpan.title = `${stars}-star legendary`;
      nameCell.append(starSpan);
    }
    if (item.itemLevel != null) nameCell.append(make("span", "item-level", `Lv ${item.itemLevel}`));
    if (item.effects.length) {
      const effects = make("ul", "effects");
      for (const effect of item.effects) effects.append(make("li", null, effect));
      nameCell.append(effects);
    }
  }

  const total = make("td", "num total");
  total.append(make("span", "count", rowTotal(item).toLocaleString()));

  tr.append(nameCell, make("td", "type", TYPE_LABELS[item.itemType] ?? item.itemType), total);
  for (const c of state.data.characters) tr.append(countCell(item.holdings[c.name]));
  return tr;
}

function renderTable() {
  const characters = state.data.characters;
  el.head.replaceChildren(
    headerCell("Item", "name", false),
    headerCell("Type", "type", false),
    headerCell("Total", "total", true),
    ...characters.map((c) => headerCell(c.name, c.name, true)),
  );

  const rows = visibleItems();
  const fragment = document.createDocumentFragment();
  for (const item of rows) fragment.append(itemRow(item));
  el.body.replaceChildren(fragment);

  el.itemCount.textContent = `${rows.length.toLocaleString()} of ${state.data.items.length.toLocaleString()} items`;
  el.table.hidden = rows.length === 0;
  if (rows.length === 0) {
    showMessage("Nothing matches these filters. Clear the search or switch to Both to see more.");
  } else {
    showMessage("");
  }
}

function render() {
  renderWarnings(state.data.warnings);
  renderCharacters();
  if (state.data.characters.length === 0) {
    el.table.hidden = true;
    el.itemCount.textContent = "";
    showMessage(
      "No dumps found in this folder. Run Invent-O-Matic at your stash box, then press Refresh. Use Pick file if Steam detection cannot find the dump.",
    );
    return;
  }
  renderTable();
}

// ---------------------------------------------------------------- wiring

let searchTimer;
el.search.addEventListener("input", () => {
  rememberView();
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => state.data && renderTable(), 120);
});

for (const control of [el.typeFilter, el.sharedOnly, el.legendaryOnly]) {
  control.addEventListener("change", () => {
    rememberView();
    if (state.data?.characters.length) renderTable();
  });
}

for (const button of el.locationButtons) {
  button.addEventListener("click", () => {
    state.location = button.dataset.location;
    rememberView();
    for (const b of el.locationButtons) b.setAttribute("aria-checked", String(b === button));
    if (state.data && state.data.characters.length) renderTable();
  });
}

el.choose.addEventListener("click", chooseFolder);
const importStatus = document.getElementById("import-status");
const animateRefresh = document.getElementById("animate-refresh");
animateRefresh.checked = savedView.animate !== false;
animateRefresh.addEventListener("change", rememberView);
const refreshBrahmin = document.getElementById("import-brahmin");
const confirmImport = document.getElementById("confirm-import");
const pickSource = document.getElementById("pick-source");
const autoSource = document.getElementById("auto-source");
let importing = false;
let noticeTimer;

function importNotice(message) {
  clearTimeout(noticeTimer);
  importStatus.textContent = message ?? "";
  if (message?.startsWith("Saved ")) {
    noticeTimer = setTimeout(() => { importStatus.textContent = ""; }, 5000);
  }
}

async function setSource(clear) {
  try {
    const path = await invoke("pick_source", { clear });
    if (clear || path) importNotice(path ? "Source selected. Press Refresh to import." : "Steam auto-detection enabled.");
  } catch (err) {
    importNotice(String(err));
  }
}

async function refresh() {
  if (!state.folder || importing || state.loading) return;
  importing = true;
  refreshBrahmin.hidden = !animateRefresh.checked || document.hidden || !document.hasFocus();
  for (const button of [el.refresh, el.choose, pickSource, autoSource]) button.disabled = true;
  importNotice("Checking for an inventory dump…");
  try {
    let result = await invoke("refresh_inventory", { confirmation: null, cancel: false });
    refreshBrahmin.hidden = true;
    if (result.status === "confirm") {
      document.getElementById("confirm-import-message").textContent = result.message;
      confirmImport.returnValue = "cancel";
      confirmImport.showModal();
      await new Promise(resolve => confirmImport.addEventListener("close", resolve, { once: true }));
      result = await invoke("refresh_inventory", {
        confirmation: result.id,
        cancel: confirmImport.returnValue !== "overwrite",
      });
    }
    await load();
    importNotice(result.notice);
  } catch (err) {
    await load();
    importNotice(String(err));
  } finally {
    importing = false;
    refreshBrahmin.hidden = true;
    for (const button of [el.choose, pickSource, autoSource]) button.disabled = false;
    el.refresh.disabled = !state.folder;
  }
}

window.addEventListener("blur", () => { refreshBrahmin.hidden = true; });
document.addEventListener("visibilitychange", () => {
  if (document.hidden) refreshBrahmin.hidden = true;
});
el.refresh.addEventListener("click", refresh);
pickSource.addEventListener("click", () => setSource(false));
autoSource.addEventListener("click", () => setSource(true));

function showHelp() {
  if (!el.help.open) el.help.showModal();
}

el.openHelp.addEventListener("click", showHelp);
el.closeHelp.addEventListener("click", () => el.help.close());
el.help.addEventListener("click", (event) => {
  if (event.target === el.help) el.help.close();
});

document.addEventListener("keydown", (event) => {
  if (event.key === "F1") {
    event.preventDefault();
    showHelp();
  } else if (el.help.open || confirmImport.open || importing) {
    return;
  } else if (event.key === "F5" || (event.ctrlKey && event.key.toLowerCase() === "r")) {
    event.preventDefault();
    refresh();
  } else if (event.ctrlKey && event.key.toLowerCase() === "o") {
    event.preventDefault();
    chooseFolder();
  } else if ((event.key === "/" || (event.ctrlKey && event.key.toLowerCase() === "f")) && document.activeElement !== el.search) {
    event.preventDefault();
    el.search.focus();
    el.search.select();
  } else if (event.key === "Escape" && document.activeElement === el.search) {
    el.search.value = "";
    rememberView();
    if (state.data) renderTable();
  }
});

document.addEventListener("contextmenu", (event) => {
  if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
});

(async function start() {
  try {
    state.folder = await invoke("current_folder");
  } catch (err) {
    showMessage(String(err), true);
    return;
  }
  showFolder();
  if (state.folder) {
    await load();
  } else {
    showMessage("Choose the folder your Invent-O-Matic dumps are saved in. One dump per character.", false, true);
  }
})();
