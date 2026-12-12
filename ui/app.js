/**
 * @file Desktop webview for B for Brahmin Item Search.
 *
 * Plain script with no build step, served from `ui/` under a strict CSP. All
 * data comes from the Rust commands in `src-tauri/src/commands.rs` through
 * `invoke`; the webview never sends a filesystem path. Rust owns filtering,
 * grouping, and sorting: this script sends the current query with the loaded
 * revision, renders the projection it gets back, and keeps only presentation
 * state (collapse, selection, tab) locally. View preferences persist in
 * `localStorage` under `inventory-view`.
 */
"use strict";

// Dump contents are untrusted game data: render them only with textContent, never innerHTML.

const { invoke } = window.__TAURI__.core;

/** Shared category catalog as `[key, label]` pairs, in display order. */
let categoryDefinitions = [];
/** Category and item-type labels keyed by catalog key. */
let categoryLabels = new Map();

/** Item indices the user selected for export; survives filter changes. */
const selectedExportItems = new Set();
/** Item indices of the rows currently shown, in display order. */
let currentExportItems = [];
/** Sequence number of the latest view request; older responses are dropped. */
let viewRequest = 0;
/** Whether a view request is in flight; export is disabled meanwhile. */
let projecting = false;

/**
 * Core app state.
 *
 * `data` is the loaded comparison including its `revision`; `sort.key` is
 * `name`, `total`, or `character:<name>`, and `sort.dir` is `1` or `-1`.
 */
const state = {
  folder: null,
  data: null,
  loading: false,
  location: "both",
  sort: { key: "name", dir: 1 },
};

/** Elements of the main window, looked up once. */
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
  exportScope: document.getElementById("export-scope"),
  exportCount: document.getElementById("export-count"),
  selectFiltered: document.getElementById("select-filtered"),
  clearExportSelection: document.getElementById("clear-export-selection"),
  empty: document.getElementById("empty"),
  help: document.getElementById("help"),
  openHelp: document.getElementById("open-help"),
  closeHelp: document.getElementById("close-help"),
};

/** View preferences restored from, and written back to, `localStorage`. */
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
/** Category keys hidden by the category filter. */
const hiddenCategories = new Set(Array.isArray(savedView.hiddenCategories) ? savedView.hiddenCategories : []);
/** Category keys whose sections are collapsed. */
const collapsedCategories = new Set(Array.isArray(savedView.collapsedCategories) ? savedView.collapsedCategories : []);
/**
 * Saved character filter, matched case-insensitively once data loads so a
 * renamed-case character keeps the filter.
 */
let selectedCharacter = typeof savedView.character === "string" ? savedView.character : "";
/** Tab names; each has `<name>-tab` and `<name>-view` elements. */
const views = ["inventory", "characters"];
/** Currently selected tab. */
let activeView = views.includes(savedView.view) ? savedView.view : "inventory";
if ((savedView.sort?.key === "name" || savedView.sort?.key === "total" || savedView.sort?.key?.startsWith?.("character:")) && [1, -1].includes(savedView.sort.dir)) {
  state.sort = savedView.sort;
}
el.sort.value = `${state.sort.key}:${state.sort.dir}`;

/** Saves the current view preferences; storage failures are ignored. */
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

/**
 * Creates an element. Text is set with `textContent`, so untrusted dump data
 * is never parsed as HTML.
 * @param {string} tag Element name.
 * @param {string | null} [className] Class attribute, if any.
 * @param {string} [text] Text content, if any.
 * @returns {HTMLElement}
 */
function make(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/**
 * Describes how long ago a snapshot was updated.
 * @param {number | null | undefined} unixMs Update time in Unix milliseconds.
 * @returns {string} For example `updated 5 min ago`.
 */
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

/**
 * Opens the native folder picker through Rust and loads the chosen folder.
 * Ignored while another import, source, snapshot, or load operation runs.
 */
async function chooseFolder() {
  if (managingSnapshots || importing || choosingSource || state.loading) return;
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

/**
 * Loads the current folder into a new revision and renders it, resetting
 * the export selection. On failure, clears every view and shows the error.
 */
async function load() {
  if (!state.folder || state.loading) return;
  state.loading = true;
  viewRequest++;
  projecting = false;
  el.refresh.disabled = true;
  el.sections.inert = true;
  syncExportControls();
  try {
    state.data = await invoke("load_inventory");
    selectedExportItems.clear();
    el.exportScope.value = "filtered";
    populateCharacterFilter();
    await render();
  } catch (err) {
    state.data = null;
    currentExportItems = [];
    selectedExportItems.clear();
    renderWarnings([]);
    el.characters.replaceChildren();
    document.getElementById("characters-empty").hidden = false;
    el.sections.replaceChildren();
    el.itemCount.textContent = "";
    el.resultActions.hidden = true;
    showMessage(String(err), true);
  } finally {
    state.loading = false;
    el.sections.inert = false;
    syncExportControls();
    el.refresh.disabled = !state.folder || choosingSource;
  }
}

/** Shows the current folder path in the header. */
function showFolder() {
  // LRM marks keep the path's slashes in place inside the right-to-left box used for start-truncation.
  el.folderPath.textContent = state.folder ? `‎${state.folder}‎` : "No folder chosen";
  el.folderPath.title = state.folder ?? "";
  el.refresh.disabled = !state.folder;
}

// ---------------------------------------------------------------- rendering

/**
 * Shows a message in the empty-state area, or clears it when `text` is empty.
 * @param {string} text Message to show.
 * @param {boolean} [isError] Styles the message as an error and omits the brahmin.
 * @param {boolean} [withButton] Adds a Choose folder button.
 */
function showMessage(text, isError, withButton) {
  el.empty.replaceChildren();
  el.empty.classList.toggle("error", Boolean(isError));
  if (!text) return;
  if (!isError) {
    const brahmin = make("div", "empty-brahmin brahmin-rest");
    brahmin.setAttribute("aria-hidden", "true");
    addBrahmin(brahmin, "rest");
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

/**
 * Rebuilds the character filter and character sort options for the loaded
 * characters, falling back to name order if the saved sort character is gone.
 */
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

/**
 * Lists the files that were skipped while scanning the folder.
 * @param {string[]} warnings Scan warnings from Rust.
 */
function renderWarnings(warnings) {
  el.warnings.replaceChildren();
  el.warnings.hidden = warnings.length === 0;
  if (!warnings.length) return;
  el.warnings.append(make("span", null, `${warnings.length} file${warnings.length === 1 ? " was" : "s were"} skipped`));
  const list = make("ul");
  for (const warning of warnings) list.append(make("li", null, warning));
  el.warnings.append(list);
}

/** Renders the Characters tab, with a Remove button for app-imported snapshots. */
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
    if (c.recordId) {
      const remove = make("button", "btn snapshot-remove", "Remove snapshot");
      remove.type = "button";
      remove.setAttribute("aria-label", `Remove snapshot for ${c.name}`);
      remove.addEventListener("click", () => removeSnapshot(c));
      li.append(remove);
    }
    return li;
  });
  el.characters.replaceChildren(...items);
}

/**
 * Builds the Rust `Query` for the current controls.
 * @returns {object} Fields as `src-tauri/src/inventory/view.rs` expects them;
 *   `hidden` holds catalog indices, not keys.
 */
function inventoryQuery() {
  const { key, dir } = state.sort;
  return {
    query: el.search.value,
    character: el.characterFilter.value || null,
    hidden: categoryDefinitions.flatMap(([key], index) => hiddenCategories.has(key) ? [index] : []),
    location: state.location,
    shared: el.sharedOnly.checked,
    legendary: el.legendaryOnly.checked,
    sort: key === "name" ? (dir === -1 ? "ReverseName" : "Name")
      : key === "total" ? (dir === -1 ? "Quantity" : "ReverseQuantity") : "Character",
    sort_character: key.startsWith("character:") ? key.slice("character:".length) : null,
  };
}

/**
 * Creates a column heading.
 * @param {string} label Heading text.
 * @param {boolean} [numeric] Right-aligns the column.
 * @returns {HTMLTableCellElement}
 */
function headerCell(label, numeric) {
  const th = make("th", numeric ? "num" : null, label);
  th.scope = "col";
  return th;
}

/**
 * Creates a quantity cell, adding the inventory/stash split when both
 * locations are shown and both are nonzero.
 * @param {number} count Filtered quantity.
 * @param {{inventory: number, stash: number} | undefined} holding Raw holding.
 * @param {string} location Current location filter.
 * @returns {HTMLTableCellElement}
 */
function countCell(count, holding, location) {
  const td = make("td", "num");
  td.append(make("span", count ? "count" : "count zero", count ? count.toLocaleString() : "–"));
  if (location === "both" && holding && holding.inventory && holding.stash) {
    td.append(make("span", "split", `${holding.inventory} inv · ${holding.stash} stash`));
  }
  return td;
}

/**
 * Creates an item's table row: export checkbox, name with wiki link, stars,
 * level and effects, a Details button, type, total, and character columns.
 * @param {object} item Item from the loaded comparison.
 * @param {{index: number, total: number, counts: number[]}} row Projected row.
 * @param {string[]} characters Column order.
 * @param {string} category Category label, shown in the details dialog.
 * @param {string} location Current location filter.
 * @returns {HTMLTableRowElement}
 */
function itemRow(item, row, characters, category, location) {
  const tr = make("tr");

  const selectionCell = make("td", "export-selection-cell");
  const selection = make("input", "export-row-select");
  selection.type = "checkbox";
  const rowLabel = [item.name, item.stars ? `${item.stars} stars` : null, item.effects.join(", ")]
    .filter(Boolean).join(", ");
  selection.setAttribute("aria-label", `Select ${rowLabel} for export`);
  selection.checked = selectedExportItems.has(row.index);
  selection.addEventListener("change", () => {
    if (selection.checked) {
      selectedExportItems.add(row.index);
      el.exportScope.value = "selected";
    } else {
      selectedExportItems.delete(row.index);
    }
    syncExportControls();
  });
  selectionCell.append(selection);

  const nameCell = make("td", "item-identification");
  const title = make("div", "item-title");
  nameCell.append(title);
  if (item.wikiPage != null) {
    const link = make("button", "wiki-link");
    link.type = "button";
    link.setAttribute("aria-label", `Open ${item.name} in Fallout Wiki (external browser)`);
    const marker = make("span", "wiki-marker", "Wiki ↗");
    marker.setAttribute("aria-hidden", "true");
    link.append(make("span", "item-name", item.name), marker);
    link.addEventListener("click", async () => {
      try {
        await openItemWiki(item);
      } catch (error) {
        importNotice(String(error));
      }
    });
    title.append(link);
  } else {
    title.append(make("span", "item-name", item.name));
  }
  if (item.legendary) {
    const stars = Math.max(0, Math.min(5, item.stars ?? 0));
    if (stars > 0) {
      const starSpan = make("span", "stars", "★".repeat(stars));
      starSpan.title = `${stars}-star legendary`;
      title.append(starSpan);
    }
    if (item.itemLevel != null) title.append(make("span", "item-level", `Lv ${item.itemLevel}`));
    if (item.effects.length) {
      const effects = make("ul", "effects");
      for (const effect of item.effects) effects.append(make("li", null, effect));
      nameCell.append(effects);
    }
  }

  const details = make("button", "item-details-button", "Details");
  details.type = "button";
  details.setAttribute("aria-label", `View details for ${item.name}`);
  details.addEventListener("click", () => showItemDetails(item, category));
  title.append(details);

  const total = make("td", "num total");
  total.append(make("span", "count", row.total.toLocaleString()));

  tr.append(selectionCell, nameCell, make("td", "type", categoryLabels.get(item.itemType) ?? item.itemType), total);
  characters.forEach((name, index) => tr.append(countCell(row.counts[index], item.holdings[name], location)));
  return tr;
}

/** Elements of the item details dialog. */
const itemDetailDialog = document.getElementById("item-details");
const itemDetailTitle = document.getElementById("item-detail-title");
const itemDetailMeta = document.getElementById("item-detail-meta");
const itemDetailEffects = document.getElementById("item-detail-effects");
const itemDetailWiki = document.getElementById("item-detail-wiki");
const itemDetailFigure = document.getElementById("item-detail-figure");
const itemDetailImage = document.getElementById("item-detail-image");
const itemDetailHoldings = document.getElementById("item-detail-holdings");
const itemImageChoose = document.getElementById("item-image-choose");
const itemImageRemove = document.getElementById("item-image-remove");
const itemDetailStatus = document.getElementById("item-detail-status");
/** Item shown in the details dialog, or `null` when it is closed. */
let detailItem = null;
/** Whether an image change is in flight. */
let changingImage = false;

/**
 * Asks Rust to open the item's catalogued Fallout Wiki page.
 * @param {object} item Item with a `wikiPage` ID.
 * @returns {Promise<void>}
 */
function openItemWiki(item) {
  return invoke("open_wiki_page", { page: item.wikiPage });
}

/**
 * Returns the arguments that identify an item's thumbnail.
 * @param {object} item Item from the loaded comparison.
 * @returns {{itemType: string, name: string}}
 */
function itemImageKey(item) {
  return { itemType: item.itemType, name: item.name };
}

/**
 * Shows or clears the thumbnail in the details dialog.
 * @param {string | null} image Thumbnail as a `data:` URL, or `null`.
 */
function showItemImage(image) {
  itemDetailFigure.hidden = !image;
  itemImageRemove.hidden = !image;
  itemImageChoose.textContent = image ? "Replace image" : "Choose item image";
  if (image) {
    itemDetailImage.alt = `Selected image for ${detailItem.name}`;
    itemDetailImage.src = image;
  } else {
    itemDetailImage.removeAttribute("src");
    itemDetailImage.alt = "";
  }
}

/**
 * Opens the details dialog for an item and then loads its thumbnail.
 * A late thumbnail response is ignored if the dialog moved on.
 * @param {object} item Item from the loaded comparison.
 * @param {string} category Category label.
 */
async function showItemDetails(item, category) {
  if (itemDetailDialog.open || changingImage) return;
  detailItem = item;
  itemDetailTitle.textContent = item.name;
  itemDetailMeta.textContent = [
    category,
    item.stars ? `${item.stars}★` : null,
    item.itemLevel != null ? `Lv ${item.itemLevel}` : null,
  ].filter(Boolean).join(" · ");
  itemDetailEffects.replaceChildren(...item.effects.map(effect => make("li", null, effect)));
  itemDetailEffects.hidden = item.effects.length === 0;
  itemDetailWiki.hidden = item.wikiPage == null;
  itemDetailHoldings.replaceChildren(...state.data.characters.map(({ name }) => {
    const row = make("tr");
    const character = make("th", null, name);
    character.scope = "row";
    const holding = item.holdings[name];
    row.append(character, make("td", "num", (holding?.inventory ?? 0).toLocaleString()),
      make("td", "num", (holding?.stash ?? 0).toLocaleString()));
    return row;
  }));
  itemDetailStatus.textContent = "";
  showItemImage(null);
  itemImageChoose.disabled = true;
  itemDetailDialog.showModal();
  const isCurrent = () => itemDetailDialog.open && detailItem === item;
  try {
    const image = await invoke("item_image", itemImageKey(item));
    if (isCurrent() && !changingImage) showItemImage(image);
  } catch (err) {
    if (isCurrent()) itemDetailStatus.textContent = String(err);
  } finally {
    if (isCurrent() && !changingImage) itemImageChoose.disabled = false;
  }
}

/**
 * Replaces the shown item's thumbnail through the native picker, or removes it.
 * @param {boolean} remove Removes the thumbnail instead of choosing one.
 */
async function changeItemImage(remove) {
  const item = detailItem;
  if (!item || changingImage) return;
  changingImage = true;
  itemImageChoose.disabled = itemImageRemove.disabled = true;
  itemDetailStatus.textContent = "";
  try {
    const result = await invoke("change_item_image", { ...itemImageKey(item), remove });
    if (itemDetailDialog.open && detailItem === item && result.status !== "cancelled") {
      showItemImage(result.image ?? null);
      itemDetailStatus.textContent = remove ? "Image removed." : "Image saved on this device.";
    }
  } catch (err) {
    if (itemDetailDialog.open) itemDetailStatus.textContent = String(err);
  } finally {
    changingImage = false;
    itemImageChoose.disabled = itemImageRemove.disabled = false;
  }
}

itemDetailDialog.addEventListener("close", () => {
  showItemImage(null);
  detailItem = null;
});
itemImageChoose.addEventListener("click", () => changeItemImage(false));
itemImageRemove.addEventListener("click", () => changeItemImage(true));
itemDetailWiki.addEventListener("click", async () => {
  try {
    if (detailItem?.wikiPage != null) await openItemWiki(detailItem);
  } catch (err) {
    itemDetailStatus.textContent = String(err);
  }
});

/**
 * Records a category section's open or closed state.
 * @param {HTMLDetailsElement} section Category section.
 */
function syncCollapsed(section) {
  const category = section.dataset.category;
  if (section.open) collapsedCategories.delete(category);
  else collapsedCategories.add(category);
}

/**
 * Requests the projection for the current query and renders the category
 * tables.
 *
 * Responses for an older request or revision are discarded, so fast typing
 * or a reload never shows stale rows.
 * @returns {Promise<boolean>} Whether this request's rows were rendered.
 */
async function renderTable() {
  const snapshot = state.data;
  if (!snapshot) return false;
  for (const section of el.sections.children) syncCollapsed(section);
  rememberView();
  const request = ++viewRequest;
  const query = inventoryQuery();
  const isCurrent = () => request === viewRequest && state.data === snapshot;
  projecting = true;
  syncExportControls();
  try {
    const { characters, groups } = await invoke("view_inventory", { revision: snapshot.revision, query });
    if (!isCurrent()) return false;
    // A category can be opened or closed while this projection is running.
    for (const section of el.sections.children) syncCollapsed(section);
    currentExportItems = groups.flatMap(group => group.rows.map(row => row.index));
    el.sections.replaceChildren();
    for (const group of groups) {
      const [category, label] = categoryDefinitions[group.category];
      const section = make("details", "inventory-category");
      section.dataset.category = category;
      section.open = !collapsedCategories.has(category);
      const summary = make("summary", null, label);
      summary.append(make("span", "category-total", `${group.quantity.toLocaleString()} total`));
      section.addEventListener("toggle", () => {
        if (!section.isConnected) return;
        syncCollapsed(section);
        rememberView();
      });
      const wrap = make("div", "category-table");
      const table = make("table");
      table.setAttribute("aria-label", label);
      const headings = table.createTHead().insertRow();
      headings.append(headerCell("Select"), headerCell("Item"), headerCell("Type"), headerCell("Total", true),
        ...characters.map(name => headerCell(name, true)));
      const body = table.createTBody();
      for (const row of group.rows) body.append(itemRow(snapshot.items[row.index], row, characters, label, query.location));
      wrap.append(table);
      section.append(summary, wrap);
      el.sections.append(section);
    }
    const count = currentExportItems.length;
    el.resultActions.hidden = count === 0 && selectedExportItems.size === 0;
    el.itemCount.textContent = `${count.toLocaleString()} of ${snapshot.items.length.toLocaleString()} items`;
    showMessage(count ? "" : "Nothing matches these filters.");
    return true;
  } catch (error) {
    if (isCurrent()) {
      currentExportItems = [];
      el.sections.replaceChildren();
      el.itemCount.textContent = "";
      el.resultActions.hidden = true;
      showMessage(String(error), true);
    }
    return false;
  } finally {
    if (isCurrent()) {
      projecting = false;
      syncExportControls();
    }
  }
}

/** Renders warnings, characters, and the inventory for loaded data. */
async function render() {
  renderWarnings(state.data.warnings);
  renderCharacters();
  if (state.data.characters.length === 0) {
    currentExportItems = [];
    el.sections.replaceChildren();
    el.itemCount.textContent = "";
    el.resultActions.hidden = true;
    showMessage(
      "No dumps found in this folder. Run Invent-O-Matic at your stash box, then press Refresh. Use Choose source file if Steam detection cannot find the dump.",
    );
    return;
  }
  await renderTable();
}

// ---------------------------------------------------------------- wiring

/** Debounce timer for search input. */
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

/** Category filter checkboxes keyed by category key. */
const categoryInputs = new Map();

/**
 * Shows every category, or only one.
 * @param {string} [only] Key of the only category to show.
 */
function showCategories(only) {
  for (const [category, input] of categoryInputs) {
    input.checked = !only || category === only;
    if (input.checked) hiddenCategories.delete(category);
    else hiddenCategories.add(category);
  }
  rememberView();
  if (state.data?.characters.length) renderTable();
}

/**
 * Stores the category catalog and builds the category filter.
 *
 * Preferences saved by older versions held a single `type`; it is migrated
 * by hiding every other category.
 * @param {Array<[string, string]>} definitions Catalog as `[key, label]` pairs.
 */
function populateCategories(definitions) {
  categoryDefinitions = definitions;
  categoryLabels = new Map(definitions);
  if (categoryLabels.has(savedView.type)) {
    for (const [category] of definitions) if (category !== savedView.type) hiddenCategories.add(category);
  }
  const allCategories = make("button", "btn", "Show all");
  allCategories.type = "button";
  allCategories.addEventListener("click", () => showCategories());
  el.categories.append(allCategories);

  for (const [category, title] of definitions) {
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
    only.setAttribute("aria-label", `Show only ${title}`);
    only.addEventListener("click", () => showCategories(category));
    label.append(input, make("span", null, title));
    choice.append(label, only);
    el.categories.append(choice);
  }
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

/**
 * Updates the export row count and enables or disables the export controls.
 * Selected rows hidden by the current filters are counted separately.
 */
function syncExportControls() {
  const checked = currentExportItems.reduce((sum, index) => sum + Number(selectedExportItems.has(index)), 0);
  const count = el.exportScope.value === "selected" ? checked : currentExportItems.length;
  const hiddenSelection = selectedExportItems.size - checked;
  const noun = count === 1 ? "row" : "rows";
  el.exportCount.textContent = `${count.toLocaleString()} ${noun}${hiddenSelection ? ` · ${hiddenSelection} selected outside filters` : ""}`;
  el.selectFiltered.disabled = state.loading || projecting || currentExportItems.length === 0;
  el.clearExportSelection.disabled = selectedExportItems.size === 0;
  for (const button of exportButtons) button.disabled = state.loading || exporting || projecting || count === 0;
}

el.exportScope.addEventListener("change", syncExportControls);
el.selectFiltered.addEventListener("click", async () => {
  clearTimeout(searchTimer);
  if (!await renderTable()) return;
  for (const index of currentExportItems) selectedExportItems.add(index);
  for (const input of el.sections.querySelectorAll(".export-row-select")) input.checked = true;
  el.exportScope.value = "selected";
  syncExportControls();
});
el.clearExportSelection.addEventListener("click", () => {
  selectedExportItems.clear();
  for (const input of el.sections.querySelectorAll(".export-row-select")) input.checked = false;
  el.exportScope.value = "filtered";
  syncExportControls();
});

/** Export formats; each has an `export-<format>` button. */
const exportFormats = ["csv", "json", "txt"];
const exportButtons = exportFormats.map(format => document.getElementById(`export-${format}`));
/** Whether an export is in flight. */
let exporting = false;
exportFormats.forEach((format, index) => {
  exportButtons[index].addEventListener("click", async () => {
    const snapshot = state.data;
    if (!snapshot || state.loading || exporting || projecting) return;
    exporting = true;
    syncExportControls();
    el.exportStatus.textContent = "";
    try {
      const saved = await invoke("save_export", {
        revision: snapshot.revision,
        query: inventoryQuery(),
        selection: el.exportScope.value === "selected" ? [...selectedExportItems] : null,
        format,
      });
      if (saved) {
        const noun = saved.rows === 1 ? "row" : "rows";
        el.exportStatus.textContent = `Exported ${saved.rows.toLocaleString()} ${noun} to ${saved.path}`;
      }
    } catch (error) {
      el.exportStatus.textContent = `Export failed: ${error}`;
    } finally {
      exporting = false;
      syncExportControls();
    }
  });
});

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

/**
 * Switches tabs, following the ARIA tabs pattern.
 * @param {string} view Tab name from {@link views}.
 * @param {boolean} [focus] Moves focus to the tab.
 */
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
/** Refresh status and brahmin animation elements. */
const importStatus = document.getElementById("import-status");
const animateBrahmin = document.getElementById("animate-brahmin");
const headerBrahmin = document.getElementById("header-brahmin");
const importBrahmin = document.getElementById("import-brahmin");

/**
 * Fills a container with a brahmin pose from its `<template>`.
 * @param {Element} container Element to fill.
 * @param {string} pose Pose name; the template id is `brahmin-<pose>`.
 */
function addBrahmin(container, pose) {
  const art = document.getElementById(`brahmin-${pose}`);
  container.replaceChildren(art.content.cloneNode(true));
}

for (const container of document.querySelectorAll("[data-brahmin]")) {
  addBrahmin(container, container.dataset.brahmin);
}

/** Applies the motion preference and pauses animation while the window is unfocused. */
function updateBrahminMotion() {
  document.body.classList.toggle("brahmin-animated", animateBrahmin.checked);
  document.body.classList.toggle("brahmin-paused", document.hidden || !document.hasFocus());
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
/** Source selection elements. */
const confirmImport = document.getElementById("confirm-import");
const pickSource = document.getElementById("pick-source");
const autoSource = document.getElementById("auto-source");
const sourcePath = document.getElementById("source-path");
/** Whether a manual source is set, rather than Steam auto-detect. */
let manualSource = false;
/** Whether a source change is in flight. */
let choosingSource = false;

/**
 * Describes the refresh source in the header.
 * @param {string | null} path Source path, if known.
 * @param {boolean} [checked] Whether discovery ran, so a missing path means none was found.
 * @param {boolean} [used] Whether the path was just used by Refresh.
 * @param {object | null} [preview] Auto-detect preview from `preview_source`.
 */
function showSource(path, checked = false, used = false, preview = null) {
  const labels = { new: "New dump", current: "Current dump", old: "Older dump", different: "Different dump" };
  if (preview) {
    sourcePath.textContent = `Source · Auto-detected: ${preview.character} (Lv ${preview.level}) · ${labels[preview.status]} · ${preview.path}`;
    return;
  }
  if (manualSource && path) sourcePath.textContent = `Source · Manual: ${path}`;
  else if (path) sourcePath.textContent = `Source · ${used ? "Auto-detected" : "Steam candidate"}: ${path}`;
  else sourcePath.textContent = checked ? "Source · No Steam dump found. Choose source file to set the path."
    : "Source · Steam auto-detect";
}
/** Whether a Refresh is in flight. */
let importing = false;
/** Timer that clears a success notice. */
let noticeTimer;

/**
 * Shows a Refresh status message with the matching brahmin pose. Success
 * messages (starting with `Saved `) clear themselves after five seconds.
 * @param {string | null | undefined} message Message to show.
 * @param {boolean} [working] Shows the walking pose for work in progress.
 */
function importNotice(message, working = false) {
  clearTimeout(noticeTimer);
  const saved = message?.startsWith("Saved ");
  importStatus.textContent = message ?? "";
  importBrahmin.hidden = !working && !saved;
  if (!importBrahmin.hidden) {
    const pose = working ? "walk" : "rest";
    importBrahmin.classList.toggle("brahmin-working", working);
    importBrahmin.classList.toggle("brahmin-rest", !working);
    importBrahmin.classList.toggle("brahmin-cheer", saved);
    addBrahmin(importBrahmin, pose);
  }
  if (saved) noticeTimer = setTimeout(() => importNotice(""), 5000);
}

/**
 * Chooses a manual source through the native picker, or returns to Steam
 * auto-detect and previews what it finds.
 * @param {boolean} clear Returns to auto-detect instead of picking a file.
 */
async function setSource(clear) {
  if (choosingSource || importing || managingSnapshots) return;
  choosingSource = true;
  for (const button of [pickSource, autoSource, el.refresh]) button.disabled = true;
  try {
    const path = await invoke("pick_source", { clear });
    if (clear || path) {
      manualSource = !clear;
      if (clear) {
        showSource(null);
        importNotice("Checking Steam for an inventory dump…", true);
        const preview = await invoke("preview_source");
        showSource(preview?.path, true, false, preview);
        importNotice(preview ? "Press Refresh to import." : "");
      } else {
        showSource(path, true);
        importNotice("Press Refresh to import.");
      }
    }
  } catch (err) {
    importNotice(String(err));
  } finally {
    choosingSource = false;
    for (const button of [pickSource, autoSource]) button.disabled = false;
    el.refresh.disabled = !state.folder || state.loading;
  }
}

/**
 * Runs Refresh. When Rust asks for confirmation, shows the Overwrite dialog
 * and sends the answer back, then reloads the folder either way.
 */
async function refresh() {
  if (!state.folder || importing || choosingSource || state.loading || managingSnapshots) return;
  importing = true;
  headerBrahmin.classList.add("walking");
  for (const button of [el.refresh, el.choose, pickSource, autoSource]) button.disabled = true;
  importNotice("Checking for an inventory dump…", true);
  try {
    let result = await invoke("refresh_inventory", { confirmation: null, cancel: false });
    showSource(result.source, true, true);
    if (result.status === "confirm") {
      headerBrahmin.classList.remove("walking");
      importBrahmin.hidden = true;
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

/** Snapshot management elements. */
const snapshotStatus = document.getElementById("snapshot-status");
const removeDialog = document.getElementById("remove-snapshot");
/** Whether a snapshot removal, backup, or restore is in flight. */
let managingSnapshots = false;

/**
 * Runs a snapshot action unless another operation is in progress, showing
 * any error in the snapshot status line.
 * @param {() => Promise<void>} action Action to run.
 */
async function manageSnapshots(action) {
  if (managingSnapshots || importing || choosingSource || state.loading) return;
  managingSnapshots = true;
  snapshotStatus.textContent = "";
  try {
    await action();
  } catch (err) {
    snapshotStatus.textContent = String(err);
  } finally {
    managingSnapshots = false;
  }
}

/**
 * Confirms and removes a character's imported snapshot, then reloads.
 * @param {object} character Character summary with a `recordId`.
 * @returns {Promise<void>}
 */
function removeSnapshot(character) {
  return manageSnapshots(async () => {
    document.getElementById("remove-snapshot-message").textContent =
      `Remove the imported snapshot for ${character.name}? Any manually copied dump remains available.`;
    removeDialog.returnValue = "cancel";
    removeDialog.showModal();
    await new Promise(resolve => removeDialog.addEventListener("close", resolve, { once: true }));
    if (removeDialog.returnValue !== "remove") return;
    await invoke("remove_snapshot", { recordId: character.recordId, updatedUnixMs: character.updatedUnixMs });
    await load();
    snapshotStatus.textContent = `Removed ${character.name}’s imported snapshot.`;
  });
}

document.getElementById("backup-snapshots").addEventListener("click", () => manageSnapshots(async () => {
  const count = await invoke("backup_snapshots");
  if (count != null) snapshotStatus.textContent = `Backed up ${count} snapshot${count === 1 ? "" : "s"}.`;
}));

document.getElementById("restore-snapshots").addEventListener("click", () => manageSnapshots(async () => {
  const folder = await invoke("restore_snapshots");
  if (folder) {
    state.folder = folder;
    showFolder();
    await load();
    snapshotStatus.textContent = "Restored and opened the snapshots folder.";
  }
}));

/** About and diagnostics dialog elements. */
const diagnosticsDialog = document.getElementById("diagnostics");
const diagnosticText = document.getElementById("diagnostic-text");
const aboutBuildInfo = document.getElementById("about-build-info");
const diagnosticStatus = document.getElementById("diagnostic-status");
const verboseImport = document.getElementById("verbose-import");

/**
 * Loads diagnostics into the About dialog, first saving the verbose logging
 * preference when one is given.
 * @param {boolean | null} [verbose] New verbose logging preference.
 */
async function updateDiagnostics(verbose = null) {
  const details = await invoke("diagnostics", { verbose });
  verboseImport.checked = details.verboseImport;
  diagnosticText.value = details.log;
  aboutBuildInfo.textContent = details.buildInfo;
}

document.getElementById("open-about").addEventListener("click", async () => {
  diagnosticStatus.textContent = "";
  diagnosticText.value = "";
  aboutBuildInfo.textContent = "";
  diagnosticsDialog.showModal();
  try {
    await updateDiagnostics();
  } catch (err) {
    diagnosticStatus.textContent = String(err);
  }
});

verboseImport.addEventListener("change", async () => {
  verboseImport.disabled = true;
  try {
    await updateDiagnostics(verboseImport.checked);
    diagnosticStatus.textContent = "Diagnostic preference saved.";
  } catch (err) {
    verboseImport.checked = !verboseImport.checked;
    diagnosticStatus.textContent = String(err);
  } finally {
    verboseImport.disabled = false;
  }
});

/**
 * Copies a report to the clipboard through the diagnostic text box,
 * leaving it selected for manual copying when the clipboard is unavailable.
 * @param {() => string | Promise<string>} read Produces the report.
 */
async function copyDiagnosticText(read) {
  try {
    diagnosticText.value = await read();
  } catch (err) {
    diagnosticStatus.textContent = String(err);
    return;
  }
  if (!diagnosticText.value) {
    diagnosticStatus.textContent = "No report available.";
    return;
  }
  try {
    diagnosticText.focus();
    diagnosticText.select();
    if (!document.execCommand("copy")) await navigator.clipboard.writeText(diagnosticText.value);
    diagnosticStatus.textContent = "Copied to clipboard.";
  } catch {
    diagnosticStatus.textContent = "Copy was unavailable. You can copy the selected text manually.";
  }
}

document.getElementById("copy-build-info").addEventListener("click", () =>
  copyDiagnosticText(() => aboutBuildInfo.textContent));
document.getElementById("copy-diagnostics").addEventListener("click", () =>
  copyDiagnosticText(async () => (await invoke("diagnostics", { verbose: null })).log));
document.getElementById("copy-system-info").addEventListener("click", () =>
  copyDiagnosticText(() => invoke("system_info")));

/** Opens the F1 help dialog. */
function showHelp() {
  if (!el.help.open) el.help.showModal();
}

el.openHelp.addEventListener("click", showHelp);
el.closeHelp.addEventListener("click", () => el.help.close());
el.help.addEventListener("click", (event) => {
  if (event.target === el.help) el.help.close();
});

document.addEventListener("keydown", (event) => {
  if (diagnosticsDialog.open || removeDialog.open || itemDetailDialog.open) return;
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
  if (!(event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement)) event.preventDefault();
});

/**
 * Startup: loads the category catalog, current folder, and source, then the
 * saved folder's data without importing a snapshot.
 */
(async function start() {
  try {
    populateCategories(await invoke("inventory_categories"));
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
