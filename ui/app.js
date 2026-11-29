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

const CATEGORY_ORDER = [
  "WEAPON", "ARMOR", "APPAREL", "FOOD_WATER", "AID", "BOBBLEHEADS", "MAGAZINES",
  "MISC", "HOLO", "NOTES", "JUNK", "MODS", "AMMO", "OTHER",
];
const CATEGORY_LABELS = { ...TYPE_LABELS, BOBBLEHEADS: "Bobbleheads", MAGAZINES: "Magazines" };
const MAGAZINE_SERIES = /^(astoundingly awesome tales|backwoodsman|grognak the barbarian|guns and bullets|live & love|scouts[’'] life|tales from the west virginia hills|tesla science|tumblers today|u\.s\. covert operations manual|unstoppables)\b/i;

function categoryOf(item) {
  if (!["AID", "NOTES", "MISC", "OTHER"].includes(item.itemType)) return item.itemType;
  if (/^(?:vault[- ]tec\s+)?bobblehead\s*:/i.test(item.name)) return "BOBBLEHEADS";
  if (MAGAZINE_SERIES.test(item.name)) return "MAGAZINES";
  return item.itemType;
}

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
  characterFilter: document.getElementById("character-filter"),
  categories: document.getElementById("category-options"),
  sections: document.getElementById("category-sections"),
  sort: document.getElementById("item-sort"),
  characterSort: document.getElementById("character-sort"),
  locationButtons: document.querySelectorAll(".segmented button"),
  sharedOnly: document.getElementById("shared-only"),
  legendaryOnly: document.getElementById("legendary-only"),
  warnings: document.getElementById("warnings"),
  characters: document.getElementById("characters"),
  itemCount: document.getElementById("item-count"),
  resultActions: document.getElementById("result-actions"),
  exportStatus: document.getElementById("export-status"),
  empty: document.getElementById("empty"),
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
const hiddenCategories = new Set(Array.isArray(savedView.hiddenCategories) ? savedView.hiddenCategories : []);
if (savedView.type && CATEGORY_ORDER.includes(savedView.type)) {
  for (const category of CATEGORY_ORDER) if (category !== savedView.type) hiddenCategories.add(category);
}
const collapsedCategories = new Set(Array.isArray(savedView.collapsedCategories) ? savedView.collapsedCategories : []);
let selectedCharacter = typeof savedView.character === "string" ? savedView.character : "";
const views = ["inventory", "characters"];
let activeView = views.includes(savedView.view) ? savedView.view : "inventory";
if ((savedView.sort?.key === "name" || savedView.sort?.key === "total" || savedView.sort?.key?.startsWith?.("character:")) && [1, -1].includes(savedView.sort.dir)) {
  state.sort = savedView.sort;
}
el.sort.value = `${state.sort.key}:${state.sort.dir}`;

function rememberView() {
  savedView = {
    search: el.search.value,
    character: selectedCharacter,
    view: activeView,
    hiddenCategories: [...hiddenCategories],
    collapsedCategories: [...collapsedCategories],
    sharedOnly: el.sharedOnly.checked,
    legendaryOnly: el.legendaryOnly.checked,
    location: state.location,
    sort: state.sort,
    animate: document.getElementById("animate-brahmin").checked,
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
  return visibleCharacters().reduce((sum, c) => sum + countIn(item.holdings[c.name]), 0);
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
    populateCharacterFilter();
    render();
  } catch (err) {
    state.data = null;
    renderWarnings([]);
    el.characters.replaceChildren();
    document.getElementById("characters-empty").hidden = false;
    el.sections.replaceChildren();
    el.itemCount.textContent = "";
    el.resultActions.hidden = true;
    showMessage(String(err), true);
  } finally {
    state.loading = false;
    el.refresh.disabled = !state.folder || choosingSource;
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
  if (!isError) {
    const brahmin = make("img", "empty-brahmin");
    brahmin.src = "brand/resting-brahmin.svg";
    brahmin.alt = "";
    brahmin.width = 80;
    brahmin.height = 45;
    el.empty.append(brahmin);
  }
  el.empty.append(make("p", null, text));
  if (withButton) {
    const button = make("button", "btn btn-primary", "Choose folder");
    button.type = "button";
    button.addEventListener("click", chooseFolder);
    el.empty.append(button);
  }
}

function populateCharacterFilter() {
  const options = [new Option("All characters", "")];
  for (const character of state.data.characters) options.push(new Option(character.name, character.name));
  el.characterSort.replaceChildren(...state.data.characters.map(({ name }) =>
    new Option(`${name} quantity high to low`, `character:${name}`),
  ));
  if (state.sort.key === "name" || state.sort.key === "total") {
    el.sort.value = `${state.sort.key}:${state.sort.dir}`;
  } else {
    el.sort.value = state.sort.key;
    if (!el.sort.value) {
      state.sort = { key: "name", dir: 1 };
      el.sort.value = "name:1";
    }
  }
  const match = state.data.characters.find(({ name }) => name.toLowerCase() === selectedCharacter.toLowerCase());
  el.characterFilter.replaceChildren(...options);
  el.characterFilter.value = match?.name ?? "";
}

function visibleCharacters() {
  return el.characterFilter.value
    ? state.data.characters.filter(({ name }) => name === el.characterFilter.value)
    : state.data.characters;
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
  document.getElementById("characters-empty").hidden = state.data.characters.length > 0;
  const items = state.data.characters.map((c) => {
    const li = make("li", "character");
    li.title = c.file;
    const status = make("span", "character-updated",
      `${c.managed ? "Imported" : "Saved file"} · ${relativeTime(c.updatedUnixMs)}`);
    if (c.updatedUnixMs != null) {
      const date = new Date(c.updatedUnixMs);
      if (!Number.isNaN(date.getTime())) status.title = date.toLocaleString();
    }
    li.append(
      make("span", "character-name", c.name),
      make("span", "character-level", c.level != null ? `Lv ${c.level}` : ""),
      status,
    );
    return li;
  });
  el.characters.replaceChildren(...items);
}

function parseSearch(query) {
  let text = query.trim().toLowerCase();
  const stars = text.match(/\bstars?:\s*([1-5])\b|\b([1-5])(?:\s*[-–]\s*|\s+)stars?\b|\b([1-5])\s*★/);
  if (stars) {
    text = text.replace(stars[0], " ").trim().replace(/\s+/g, " ")
      .replace(/^show me(?:\s+|$)/, "").replace(/^all(?:\s+the)?(?:\s+|$)/, "")
      .replace(/\s+i have[?.!]*$/, "").trim();
  }
  return { text, stars: stars ? Number(stars[1] ?? stars[2] ?? stars[3]) : null };
}

function visibleItems() {
  const query = parseSearch(el.search.value);
  const sharedOnly = el.sharedOnly.checked;
  const legendaryOnly = el.legendaryOnly.checked;
  const characters = state.data.characters;

  const rows = state.data.items.filter((item) => {
    if (hiddenCategories.has(categoryOf(item))) return false;
    if (legendaryOnly && !item.legendary) return false;
    if (query.stars !== null && item.stars !== query.stars) return false;
    if (query.text) {
      const haystack = [item.name, ...item.effects].join("\n").toLowerCase();
      if (!haystack.includes(query.text)) return false;
    }
    const holders = characters.filter((c) => countIn(item.holdings[c.name]) > 0).length;
    if (holders === 0 || (el.characterFilter.value && countIn(item.holdings[el.characterFilter.value]) === 0)) return false;
    if (sharedOnly && holders < 2) return false;
    return true;
  });

  const { key, dir } = state.sort;
  const valueOf = (item) => {
    if (key === "name") return item.name.toLowerCase();
    if (key === "total") return rowTotal(item);
    return countIn(item.holdings[key.slice("character:".length)]);
  };
  rows.sort((a, b) => {
    const va = valueOf(a);
    const vb = valueOf(b);
    const cmp = typeof va === "number" ? va - vb : va.localeCompare(vb);
    return cmp * dir || a.name.localeCompare(b.name);
  });
  return rows;
}

function headerCell(label, numeric) {
  const th = make("th", numeric ? "num" : null, label);
  th.scope = "col";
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
  if (item.wikiPage != null) {
    const link = make("button", "item-name wiki-link", item.name);
    link.type = "button";
    link.title = "Open in Fallout Wiki";
    link.addEventListener("click", async () => {
      try {
        await invoke("open_wiki_page", { page: item.wikiPage });
      } catch (error) {
        importNotice(String(error));
      }
    });
    nameCell.append(link);
  } else {
    nameCell.append(make("span", "item-name", item.name));
  }
  if (item.legendary) {
    const stars = Math.max(0, Math.min(5, item.stars ?? 0));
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
  for (const c of visibleCharacters()) tr.append(countCell(item.holdings[c.name]));
  return tr;
}

function syncCollapsed(section) {
  const category = section.dataset.category;
  if (section.open) collapsedCategories.delete(category);
  else collapsedCategories.add(category);
}

function groupItems(rows) {
  const groups = new Map();
  for (const item of rows) {
    const category = categoryOf(item);
    if (!groups.has(category)) groups.set(category, []);
    groups.get(category).push(item);
  }
  return CATEGORY_ORDER.filter(category => groups.has(category)).map(category => [category, groups.get(category)]);
}

function renderTable() {
  for (const section of el.sections.children) syncCollapsed(section);
  rememberView();
  const characters = visibleCharacters();
  const rows = visibleItems();
  el.sections.replaceChildren();
  for (const [category, items] of groupItems(rows)) {
    const section = make("details", "inventory-category");
    section.dataset.category = category;
    section.open = !collapsedCategories.has(category);
    const total = items.reduce((sum, item) => sum + rowTotal(item), 0);
    const summary = make("summary", null, CATEGORY_LABELS[category]);
    summary.append(make("span", "category-total", `${total.toLocaleString()} total`));
    section.addEventListener("toggle", () => {
      if (!section.isConnected) return;
      syncCollapsed(section);
      rememberView();
    });
    const wrap = make("div", "category-table");
    const table = make("table");
    table.setAttribute("aria-label", CATEGORY_LABELS[category]);
    const headings = table.createTHead().insertRow();
    headings.append(headerCell("Item"), headerCell("Type"), headerCell("Total", true),
      ...characters.map(({ name }) => headerCell(name, true)));
    const body = table.createTBody();
    for (const item of items) body.append(itemRow(item));
    wrap.append(table);
    section.append(summary, wrap);
    el.sections.append(section);
  }
  el.resultActions.hidden = rows.length === 0;
  el.itemCount.textContent = `${rows.length.toLocaleString()} of ${state.data.items.length.toLocaleString()} items`;
  showMessage(rows.length ? "" : "Nothing matches these filters.");
}

function render() {
  renderWarnings(state.data.warnings);
  renderCharacters();
  if (state.data.characters.length === 0) {
    el.sections.replaceChildren();
    el.itemCount.textContent = "";
    el.resultActions.hidden = true;
    showMessage(
      "No dumps found in this folder. Run Invent-O-Matic at your stash box, then press Refresh. Use Choose source file if Steam detection cannot find the dump.",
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

for (const control of [el.sharedOnly, el.legendaryOnly]) {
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

const categoryInputs = new Map();

function showCategories(only) {
  for (const [category, input] of categoryInputs) {
    input.checked = !only || category === only;
    if (input.checked) hiddenCategories.delete(category);
    else hiddenCategories.add(category);
  }
  rememberView();
  if (state.data?.characters.length) renderTable();
}

const allCategories = make("button", "btn", "Show all");
allCategories.type = "button";
allCategories.addEventListener("click", () => showCategories());
el.categories.append(allCategories);

for (const category of CATEGORY_ORDER) {
  const choice = make("div", "category-choice");
  const label = make("label", "check");
  const input = make("input");
  input.type = "checkbox";
  input.checked = !hiddenCategories.has(category);
  categoryInputs.set(category, input);
  input.addEventListener("change", () => {
    if (input.checked) hiddenCategories.delete(category);
    else hiddenCategories.add(category);
    rememberView();
    if (state.data?.characters.length) renderTable();
  });
  const only = make("button", "btn", "Only");
  only.type = "button";
  only.setAttribute("aria-label", `Show only ${CATEGORY_LABELS[category]}`);
  only.addEventListener("click", () => showCategories(category));
  label.append(input, make("span", null, CATEGORY_LABELS[category]));
  choice.append(label, only);
  el.categories.append(choice);
}

for (const [id, open] of [["collapse-all", false], ["expand-all", true]]) {
  document.getElementById(id).addEventListener("click", () => {
    for (const section of el.sections.children) {
      section.open = open;
      syncCollapsed(section);
    }
    rememberView();
  });
}

function exportRows() {
  const characters = visibleCharacters();
  return groupItems(visibleItems()).flatMap(([category, items]) => items.map(item => ({
    name: item.name,
    category: CATEGORY_LABELS[category],
    type: TYPE_LABELS[item.itemType] ?? item.itemType,
    legendary: item.legendary,
    stars: item.stars,
    itemLevel: item.itemLevel,
    effects: item.effects,
    total: rowTotal(item),
    holdings: characters.map(({ name }) => {
      const holding = item.holdings[name];
      return {
        character: name,
        quantity: countIn(holding),
        ...(state.location !== "stash" && { inventory: holding?.inventory ?? 0 }),
        ...(state.location !== "inventory" && { stash: holding?.stash ?? 0 }),
      };
    }),
  })));
}

function csvCell(value) {
  if (value == null) return "";
  if (typeof value !== "string") return String(value);
  // Spreadsheet apps interpret formula-like text even in quoted CSV cells.
  const text = /^[\s\u0000-\u001f]*[=+@-]|^[\t\r\n]/.test(value) ? "'" + value : value;
  return '"' + text.replaceAll('"', '""') + '"';
}

function exportCsv(rows) {
  const locations = state.location === "both" ? ["inventory", "stash"] : [state.location];
  const headings = visibleCharacters().flatMap(({ name }) =>
    locations.map(location => `${name} (${location})`),
  );
  const lines = [["Item", "Category", "Type", "Legendary", "Stars", "Item level", "Effects", "Total", ...headings]];
  for (const row of rows) {
    lines.push([row.name, row.category, row.type, row.legendary, row.stars, row.itemLevel, row.effects.join("\n"), row.total,
      ...row.holdings.flatMap(holding => locations.map(location => holding[location]))]);
  }
  return lines.map(line => line.map(csvCell).join(",")).join("\r\n") + "\r\n";
}

const exportButtons = ["csv", "json"].map(format => document.getElementById(`export-${format}`));
for (const [index, format] of ["csv", "json"].entries()) {
  exportButtons[index].addEventListener("click", async () => {
    if (!state.data || exportButtons.some(button => button.disabled)) return;
    const rows = exportRows();
    if (!rows.length) return;
    for (const button of exportButtons) button.disabled = true;
    el.exportStatus.textContent = "";
    try {
      const content = format === "csv" ? exportCsv(rows)
        : JSON.stringify({ location: state.location, items: rows }, null, 2) + "\n";
      const saved = await invoke("save_export", { format, content });
      if (saved) el.exportStatus.textContent = `Exported ${rows.length.toLocaleString()} rows to ${format.toUpperCase()}.`;
    } catch (error) {
      el.exportStatus.textContent = `Export failed: ${error}`;
    } finally {
      for (const button of exportButtons) button.disabled = false;
    }
  });
}

el.characterFilter.addEventListener("change", () => {
  selectedCharacter = el.characterFilter.value;
  rememberView();
  if (state.data?.characters.length) renderTable();
});
el.sort.addEventListener("change", () => {
  const [key, direction] = el.sort.value.split(":");
  state.sort = key === "character" ? { key: el.sort.value, dir: -1 } : { key, dir: Number(direction) };
  rememberView();
  if (state.data?.characters.length) renderTable();
});

function selectView(view, focus = false) {
  activeView = view;
  for (const name of views) {
    const selected = name === view;
    const tab = document.getElementById(`${name}-tab`);
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
    document.getElementById(`${name}-view`).hidden = !selected;
    if (selected && focus) tab.focus();
  }
}
for (const [index, view] of views.entries()) {
  const tab = document.getElementById(`${view}-tab`);
  tab.addEventListener("click", () => {
    selectView(view);
    rememberView();
  });
  tab.addEventListener("keydown", (event) => {
    const target = {
      ArrowLeft: (index + views.length - 1) % views.length,
      ArrowRight: (index + 1) % views.length,
      Home: 0,
      End: views.length - 1,
    }[event.key];
    if (target === undefined) return;
    event.preventDefault();
    selectView(views[target], true);
    rememberView();
  });
}
selectView(activeView);

el.choose.addEventListener("click", chooseFolder);
const importStatus = document.getElementById("import-status");
const animateBrahmin = document.getElementById("animate-brahmin");
const headerBrahmin = document.getElementById("header-brahmin");

function updateBrahminMotion() {
  headerBrahmin.classList.toggle("animate", animateBrahmin.checked);
  headerBrahmin.classList.toggle("paused", document.hidden || !document.hasFocus());
}

animateBrahmin.checked = savedView.animate !== false;
animateBrahmin.addEventListener("change", () => {
  updateBrahminMotion();
  rememberView();
});
window.addEventListener("blur", updateBrahminMotion);
window.addEventListener("focus", updateBrahminMotion);
document.addEventListener("visibilitychange", updateBrahminMotion);
updateBrahminMotion();
const confirmImport = document.getElementById("confirm-import");
const pickSource = document.getElementById("pick-source");
const autoSource = document.getElementById("auto-source");
const sourcePath = document.getElementById("source-path");
let manualSource = false;
let choosingSource = false;

function showSource(path, checked = false, used = false) {
  if (manualSource && path) sourcePath.textContent = `Source · Manual: ${path}`;
  else if (path) sourcePath.textContent = `Source · ${used ? "Auto-detected" : "Steam candidate"}: ${path}`;
  else sourcePath.textContent = checked ? "Source · No Steam dump found. Choose source file to set the path."
    : "Source · Steam auto-detect";
}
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
  if (choosingSource || importing) return;
  choosingSource = true;
  for (const button of [pickSource, autoSource, el.refresh]) button.disabled = true;
  try {
    const path = await invoke("pick_source", { clear });
    if (clear || path) {
      manualSource = !clear;
      showSource(path, true);
      importNotice(path ? "Press Refresh to import." : "");
    }
  } catch (err) {
    importNotice(String(err));
  } finally {
    choosingSource = false;
    for (const button of [pickSource, autoSource]) button.disabled = false;
    el.refresh.disabled = !state.folder || state.loading;
  }
}

async function refresh() {
  if (!state.folder || importing || choosingSource || state.loading) return;
  importing = true;
  headerBrahmin.classList.add("walking");
  for (const button of [el.refresh, el.choose, pickSource, autoSource]) button.disabled = true;
  importNotice("Checking for an inventory dump…");
  try {
    let result = await invoke("refresh_inventory", { confirmation: null, cancel: false });
    showSource(result.source, true, true);
    if (result.status === "confirm") {
      headerBrahmin.classList.remove("walking");
      document.getElementById("confirm-import-message").textContent = result.message;
      confirmImport.returnValue = "cancel";
      confirmImport.showModal();
      await new Promise(resolve => confirmImport.addEventListener("close", resolve, { once: true }));
      headerBrahmin.classList.add("walking");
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
    headerBrahmin.classList.remove("walking");
    for (const button of [el.choose, pickSource, autoSource]) button.disabled = false;
    el.refresh.disabled = !state.folder;
  }
}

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
    selectView("inventory");
    rememberView();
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
  if (!choosingSource && !importing) {
    try {
      const path = await invoke("current_source");
      if (!choosingSource && !importing && !sourcePath.textContent) {
        manualSource = Boolean(path);
        showSource(path);
      }
    } catch (error) {
      importNotice(String(error));
    }
  }
  if (state.folder) {
    await load();
  } else {
    showMessage("Choose the folder your Invent-O-Matic dumps are saved in. One dump per character.", false, true);
  }
})();
