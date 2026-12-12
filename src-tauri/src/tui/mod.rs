//! Terminal client: a Ratatui interface over the same inventory, import, and
//! snapshot workflows as the desktop GUI.
//!
//! [`run`] handles command-line flags, takes the shared single-instance lock,
//! and drives an event loop that redraws `App` after every key or paste.
//! Unlike the GUI, paths are typed rather than picked, and exports, reports,
//! and backups are only ever written to new files. The view (filters,
//! collapse state, tab) persists in `terminal-view.json`.

mod render;
mod view;

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use crossterm::event::{
    self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers,
};
use crossterm::execute;

use crate::import::{Import, Prepared};
use crate::inventory::model::Comparison;
use crate::inventory::{
    export::ExportFormat,
    view::{Sort, CATEGORIES},
};
use crate::{diagnostics, settings, workflow};
use view::{Row, Rows, View};

/// Key reference shown by F1 and `--help`; keep in sync with the man page and README.
const HELP: &str = "Inventory\n  ↑ ↓, PgUp PgDn  Browse   ← →  Character columns   Enter  Toggle group\n  / or Ctrl+F      Search item names and effects (stars:3 or 3 star)\n  c  Categories    f  Character filter    l  Inventory / stash\n  s  Sort order    S  Sort by character    h  Shared items    g  Legendary only\n  + / -  Expand / collapse all   w  Open the selected item's wiki page\n  Space  Select row   A  Select filtered   x  Clear   z  Toggle export scope\n  e / E / T  Export CSV / JSON / TXT   i  Selected item details\n\nDumps\n  o or Ctrl+O  Choose folder    p  Choose source file    a  Steam auto-detect\n  F5 or r  Refresh from the source   Tab  Switch Inventory / Characters\n  d  Remove selected imported snapshot   b  Backup   u  Restore\n\nAbout\n  F2  Build details and memory   F3  Diagnostic log   F4  System info\n  v  Toggle verbose diagnostics   e  Save the open report as text\n  !  Folder warnings   F1 or ?  Help   Esc  Go back or clear search   q  Quit";

/// Result whose error is a message shown in the status line.
type Result<T> = std::result::Result<T, String>;

/// The full-window screen currently shown.
enum Screen {
    /// Inventory or Characters tab.
    Main,
    /// Category visibility menu.
    Categories,
    /// Character picker.
    Characters {
        /// Picks the sort character when set, otherwise the filter character.
        sort: bool,
    },
    /// Scrollable text report, such as help or diagnostics.
    Text {
        /// Panel title.
        title: &'static str,
        /// Report body; sanitized when drawn.
        text: String,
    },
}

/// What a text prompt's answer is used for.
enum Input {
    /// The search query.
    Search,
    /// Path of the snapshots folder to open.
    Folder,
    /// Path of a manual extractor source.
    Source,
    /// New file to export the current matches to.
    Export(ExportFormat),
    /// New file to save the given report text to.
    Report(String),
    /// New backup file.
    Backup,
    /// Backup file to restore; followed by [`Input::RestoreParent`].
    RestoreFile,
    /// Parent folder to restore the given backup into.
    RestoreParent(PathBuf),
}

/// An action awaiting a yes/no answer.
enum Confirm {
    /// Replace a saved snapshot with a prepared dump.
    Import {
        /// Destination folder.
        folder: PathBuf,
        /// Dump to import.
        dump: Box<Prepared>,
        /// Destination revision the confirmation applies to.
        revision: String,
    },
    /// Delete an imported snapshot.
    Remove {
        /// Folder holding the snapshot.
        folder: PathBuf,
        /// Snapshot record ID.
        id: String,
        /// Import time the user saw, re-checked before deleting.
        updated: Option<u64>,
    },
}

/// A dialog drawn over the current screen that captures all keys.
enum Modal {
    /// Single-line text prompt.
    Input {
        /// Prompt heading.
        title: &'static str,
        /// Text typed so far.
        text: String,
        /// Use of the answer.
        action: Input,
    },
    /// Yes/no question.
    Confirm {
        /// Question text.
        message: String,
        /// Action run on yes.
        action: Confirm,
    },
}

/// All terminal client state.
struct App {
    /// Current snapshots folder.
    folder: Option<PathBuf>,
    /// Source description shown in the header.
    source: String,
    /// Status line message.
    status: String,
    /// Persisted view preferences.
    view: View,
    /// Comparison loaded from `folder`.
    data: Option<Comparison>,
    /// Rows derived from `data` and `view`.
    rows: Option<Rows>,
    /// Item indices selected for export.
    selected_export: BTreeSet<usize>,
    /// Whether export uses the selection rather than every match.
    export_selected: bool,
    /// Screen currently shown.
    screen: Screen,
    /// Open dialog, if any.
    modal: Option<Modal>,
    /// Highlighted row on the main screen.
    selection: usize,
    /// Highlighted line on other screens.
    menu_selection: usize,
    /// First character column shown, for horizontal scrolling.
    column_offset: usize,
}

impl App {
    /// Creates the app from saved settings and view, and loads the folder.
    fn new() -> Self {
        let folder = settings::load_folder();
        let source = settings::load_source().map_or_else(
            || "Steam auto-detect".into(),
            |path| format!("Manual source: {}", path.display()),
        );
        let mut app = Self {
            folder,
            source,
            status: String::new(),
            view: load_view(),
            data: None,
            rows: None,
            selected_export: BTreeSet::new(),
            export_selected: false,
            screen: Screen::Main,
            modal: None,
            selection: 0,
            menu_selection: 0,
            column_offset: 0,
        };
        app.reload();
        app
    }

    /// Returns the current folder.
    ///
    /// # Errors
    ///
    /// Returns a hint to choose a folder when none is set.
    fn folder(&self) -> Result<&Path> {
        self.folder
            .as_deref()
            .ok_or_else(|| "Choose a snapshots folder with o.".into())
    }

    /// Reloads the folder, clears the export selection, and re-resolves saved
    /// character filters case-insensitively against the loaded names.
    fn reload(&mut self) {
        self.selected_export.clear();
        self.export_selected = false;
        self.data = match self.folder.as_deref().map(workflow::load) {
            Some(Ok(data)) => Some(data),
            Some(Err(error)) => {
                self.status = error;
                None
            }
            None => None,
        };
        if let Some(data) = &self.data {
            for name in [
                &mut self.view.rules.character,
                &mut self.view.rules.sort_character,
            ] {
                if let Some(saved) = name {
                    *name = data
                        .characters
                        .iter()
                        .find(|c| c.name.to_lowercase() == saved.to_lowercase())
                        .map(|c| c.name.clone());
                }
            }
            if !data.warnings.is_empty() && self.status.is_empty() {
                self.status = format!(
                    "{} folder warnings. Press ! to read them.",
                    data.warnings.len()
                );
            }
        }
        self.update_rows();
    }

    /// Recomputes rows and clamps the column offset and selection.
    fn update_rows(&mut self) {
        self.rows = self.data.as_ref().map(|data| self.view.rows(data));
        self.column_offset = self.column_offset.min(self.data.as_ref().map_or(0, |data| {
            self.view.rules.names(data).len().saturating_sub(1)
        }));
        self.selection = self.selection.min(self.main_len().saturating_sub(1));
    }

    /// Returns the number of selectable rows on the current main tab.
    fn main_len(&self) -> usize {
        if self.view.characters_tab {
            self.data.as_ref().map_or(0, |data| data.characters.len())
        } else {
            self.rows.as_ref().map_or(0, |rows| rows.visible.len())
        }
    }

    /// Opens a text prompt.
    fn prompt(&mut self, title: &'static str, text: String, action: Input) {
        self.modal = Some(Modal::Input {
            title,
            text,
            action,
        });
    }

    /// Shows `text` on a report screen.
    fn report(&mut self, title: &'static str, text: String) {
        self.menu_selection = 0;
        self.screen = Screen::Text { title, text };
    }

    /// Applies a submitted prompt answer.
    ///
    /// # Errors
    ///
    /// Returns a message when the path is empty or contains control
    /// characters, or the requested action fails.
    fn finish_input(&mut self, action: Input, text: String) -> Result<()> {
        if matches!(action, Input::Search) {
            self.view.rules.query = text;
            self.selection = 0;
            self.update_rows();
            save_view(&self.view);
            return Ok(());
        }
        let path = PathBuf::from(text.trim());
        if path.as_os_str().is_empty() || text.chars().any(char::is_control) {
            return Err("Enter a valid path.".into());
        }
        match action {
            Input::Folder => self.open_folder(path)?,
            Input::Source => {
                let metadata = fs::symlink_metadata(&path).map_err(|err| err.to_string())?;
                if !crate::import::regular(&metadata) {
                    return Err("Choose a regular dump file without a symlink.".into());
                }
                let path = path.canonicalize().map_err(|err| err.to_string())?;
                settings::save_source(Some(path.clone()))?;
                self.source = format!("Manual source: {}", path.display());
                self.status = "Press F5 to import.".into();
            }
            Input::Export(format) => {
                let data = self.data.as_ref().ok_or("No inventory loaded.")?;
                let matches = self.export_matches().copied().collect::<Vec<_>>();
                if matches.is_empty() {
                    return Err(
                        "No matching rows to export. Change the filters or export scope.".into(),
                    );
                }
                let path = std::path::absolute(&path).map_err(|err| err.to_string())?;
                let content = self.view.rules.export(data, &matches, format)?;
                write_new(&path, &content)?;
                self.status = format!("Exported {} rows to {}.", matches.len(), path.display());
            }
            Input::Report(text) => {
                write_new(&path, &text)?;
                self.status = format!("Saved report to {}.", path.display());
            }
            Input::Backup => {
                let count = workflow::backup(self.folder()?, &path)?;
                self.status = format!("Backed up {count} snapshots to {}.", path.display());
            }
            Input::RestoreFile => self.prompt(
                "Parent folder for restored snapshots",
                String::new(),
                Input::RestoreParent(path),
            ),
            Input::RestoreParent(archive) => {
                let restored = workflow::restore(&archive, &path)?;
                self.open_folder(restored)?;
                self.status = "Restored and opened the snapshots folder.".into();
            }
            Input::Search => unreachable!(),
        }
        Ok(())
    }

    /// Opens `path` as the snapshots folder and remembers it.
    ///
    /// # Errors
    ///
    /// Returns a message when it is not a real directory or cannot be saved.
    fn open_folder(&mut self, path: PathBuf) -> Result<()> {
        let metadata = fs::symlink_metadata(&path).map_err(|err| err.to_string())?;
        if !crate::import::directory(&metadata) {
            return Err("Choose a regular folder without a symlink.".into());
        }
        let folder = path.canonicalize().map_err(|err| err.to_string())?;
        settings::save_folder(&folder)?;
        self.folder = Some(folder);
        self.selection = 0;
        self.status.clear();
        self.reload();
        Ok(())
    }

    /// Returns to Steam auto-detection and shows what it would import.
    ///
    /// # Errors
    ///
    /// Returns a message when settings cannot be saved or discovery fails.
    fn auto_detect(&mut self) -> Result<()> {
        settings::save_source(None)?;
        self.source = "Steam auto-detect".into();
        self.status = match workflow::preview(self.folder.as_deref())? {
            Some(preview) => {
                self.source = format!(
                    "Steam: {} (Lv {}) · {} dump · {}",
                    preview.character, preview.level, preview.status, preview.path
                );
                "Press F5 to import.".into()
            }
            None => "No Steam dump found. Press p to choose a source file.".into(),
        };
        Ok(())
    }

    /// Runs Refresh, opening a confirmation when a replacement needs approval.
    ///
    /// # Errors
    ///
    /// Returns a message when no folder is set or selection or import fails.
    fn refresh(&mut self) -> Result<()> {
        let folder = self.folder()?.to_path_buf();
        self.status = match workflow::select_source(Some(&folder), false)? {
            workflow::Source::Missing => {
                "No Steam dump found. Press p to choose a source file.".into()
            }
            workflow::Source::Unchanged(path) => {
                self.source = format!("Source used: {}", path.display());
                "Dump is unchanged.".into()
            }
            workflow::Source::Prepared { path, dump } => {
                self.source = format!("Source used: {}", path.display());
                match workflow::apply(&folder, &dump, None)? {
                    Import::Unchanged => "Dump is unchanged.".into(),
                    Import::Saved(message) => message,
                    Import::Confirm { message, revision } => {
                        self.modal = Some(Modal::Confirm {
                            message,
                            action: Confirm::Import {
                                folder,
                                dump,
                                revision,
                            },
                        });
                        return Ok(());
                    }
                }
            }
        };
        self.reload();
        Ok(())
    }

    /// Asks to remove the highlighted character's imported snapshot.
    ///
    /// # Errors
    ///
    /// Returns a message when no folder is set, the Characters tab is not
    /// shown, or the snapshot was not imported by the app.
    fn remove(&mut self) -> Result<()> {
        let folder = self.folder()?.to_path_buf();
        let character = self
            .data
            .as_ref()
            .and_then(|data| data.characters.get(self.selection))
            .filter(|_| self.view.characters_tab)
            .ok_or("Select a character on the Characters tab.")?;
        let id = character
            .record_id
            .clone()
            .ok_or("Only imported snapshots can be removed here.")?;
        self.modal = Some(Modal::Confirm {
            message: format!(
                "Remove the imported snapshot for {}? Any manually copied dump remains available.",
                character.name
            ),
            action: Confirm::Remove {
                folder,
                id,
                updated: character.updated_unix_ms,
            },
        });
        Ok(())
    }

    /// Runs a confirmed action and reloads.
    ///
    /// # Errors
    ///
    /// Returns a message when the action fails or the destination changed.
    fn confirm(&mut self, action: Confirm) -> Result<()> {
        self.status = match action {
            Confirm::Import {
                folder,
                dump,
                revision,
            } => match workflow::apply(&folder, &dump, Some(&revision))? {
                Import::Saved(message) => message,
                Import::Unchanged => "Dump is unchanged.".into(),
                Import::Confirm { .. } => return Err("The snapshot changed. Refresh again.".into()),
            },
            Confirm::Remove {
                folder,
                id,
                updated,
            } => {
                workflow::remove(&folder, &id, updated)?;
                "Removed the imported snapshot.".into()
            }
        };
        self.reload();
        Ok(())
    }

    /// Returns how many rows the current export scope covers.
    fn export_count(&self) -> usize {
        if self.export_selected {
            self.export_matches().count()
        } else {
            self.rows.as_ref().map_or(0, |rows| rows.matches.len())
        }
    }

    /// Yields the matches in the current export scope.
    fn export_matches(&self) -> impl Iterator<Item = &(usize, usize)> {
        self.rows
            .iter()
            .flat_map(|rows| rows.matches.iter())
            .filter(|(_, index)| !self.export_selected || self.selected_export.contains(index))
    }

    /// Returns the highlighted item's index, if an item row is highlighted.
    fn item_index(&self) -> Option<usize> {
        if self.view.characters_tab {
            return None;
        }
        let Row::Item(index) = self.rows.as_ref()?.visible.get(self.selection)? else {
            return None;
        };
        Some(*index)
    }

    /// Returns the highlighted item, if any.
    fn item(&self) -> Option<&crate::inventory::model::ItemRow> {
        self.data.as_ref()?.items.get(self.item_index()?)
    }

    /// Handles one key event and returns whether to quit.
    ///
    /// An open modal takes every key. Global keys (F1–F4, `q`) work on any
    /// screen; the rest go to the current screen. View changes are saved.
    ///
    /// # Errors
    ///
    /// Returns the message of a failed action for the status line.
    fn key(&mut self, key: KeyEvent) -> Result<bool> {
        use KeyCode::{Backspace, Char, Down, End, Enter, Esc, Home, PageDown, PageUp, Tab, Up, F};
        if key.kind == KeyEventKind::Release {
            return Ok(false);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                Char('c') if self.modal.is_none() => return Ok(true),
                Char('o') if self.modal.is_none() => return self.main_key(Char('o')),
                Char('f') if self.modal.is_none() => return self.main_key(Char('/')),
                Char('u') => {
                    if let Some(Modal::Input { text, .. }) = &mut self.modal {
                        text.clear();
                    }
                    return Ok(false);
                }
                _ => return Ok(false),
            }
        }
        if let Some(modal) = self.modal.take() {
            match modal {
                Modal::Input {
                    title,
                    mut text,
                    action,
                } => match key.code {
                    Enter => self.finish_input(action, text)?,
                    Esc => (),
                    other => {
                        match other {
                            Char(character) => {
                                push_input(&mut text, character);
                            }
                            Backspace => {
                                text.pop();
                            }
                            _ => (),
                        }
                        self.prompt(title, text, action);
                    }
                },
                Modal::Confirm { message, action } => match key.code {
                    Char('y' | 'Y') => self.confirm(action)?,
                    Esc | Char('n' | 'N') | Enter => {
                        if matches!(action, Confirm::Import { .. }) {
                            diagnostics::record("import", "overwrite_cancelled", None);
                        }
                        self.status = "Cancelled.".into();
                    }
                    _ => self.modal = Some(Modal::Confirm { message, action }),
                },
            }
            return Ok(false);
        }
        match key.code {
            Esc if !matches!(self.screen, Screen::Main) => {
                self.screen = Screen::Main;
                return Ok(false);
            }
            F(1) | Char('?') => {
                self.report("Help", HELP.into());
                return Ok(false);
            }
            F(2) => {
                self.report("About", diagnostics::build_info());
                return Ok(false);
            }
            F(3) => {
                self.report("Diagnostic log", diagnostics::read_log());
                return Ok(false);
            }
            F(4) => {
                self.report("System information", diagnostics::system_info());
                return Ok(false);
            }
            Char('q') => return Ok(true),
            _ => (),
        }
        let len = match &self.screen {
            Screen::Main => self.main_len(),
            Screen::Categories => CATEGORIES.len(),
            Screen::Characters { .. } => self
                .data
                .as_ref()
                .map_or(1, |data| data.characters.len() + 1),
            Screen::Text { text, .. } => text.lines().count().max(1),
        };
        let position = if matches!(self.screen, Screen::Main) {
            &mut self.selection
        } else {
            &mut self.menu_selection
        };
        *position = match key.code {
            Up => position.saturating_sub(1),
            Down => position.saturating_add(1).min(len.saturating_sub(1)),
            PageUp => position.saturating_sub(10),
            PageDown => position.saturating_add(10).min(len.saturating_sub(1)),
            Home => 0,
            End => len.saturating_sub(1),
            _ => *position,
        };
        match &self.screen {
            Screen::Categories => {
                let category = self.menu_selection;
                match key.code {
                    Char(' ') | Enter => {
                        if !self.view.rules.hidden.remove(&category) {
                            self.view.rules.hidden.insert(category);
                        }
                    }
                    Char('o') => {
                        self.view.rules.hidden = (0..CATEGORIES.len())
                            .filter(|index| *index != category)
                            .collect()
                    }
                    Char('a') => self.view.rules.hidden.clear(),
                    _ => return Ok(false),
                }
            }
            Screen::Characters { sort } if key.code == Enter => {
                let name = self
                    .menu_selection
                    .checked_sub(1)
                    .and_then(|index| self.data.as_ref()?.characters.get(index))
                    .map(|c| c.name.clone());
                if *sort {
                    self.view.rules.sort_character = name;
                    self.view.rules.sort = if self.view.rules.sort_character.is_some() {
                        Sort::Character
                    } else {
                        Sort::Name
                    };
                } else {
                    self.view.rules.character = name;
                }
                self.selection = 0;
                self.screen = Screen::Main;
            }
            Screen::Text { text, .. } => match key.code {
                Char('e') => self.prompt(
                    "Save report to a new file",
                    "item-search-report.txt".into(),
                    Input::Report(text.clone()),
                ),
                Char('v') => {
                    let enabled = !settings::verbose_import();
                    settings::set_verbose_import(enabled)?;
                    self.status = format!(
                        "Verbose import logging {}.",
                        if enabled { "enabled" } else { "disabled" }
                    );
                }
                _ => (),
            },
            Screen::Main if key.code == Tab => {
                self.view.characters_tab = !self.view.characters_tab;
                self.selection = 0;
            }
            Screen::Main => return self.main_key(key.code),
            _ => return Ok(false),
        }
        self.update_rows();
        save_view(&self.view);
        Ok(false)
    }

    /// Handles a key on the main screen and returns whether to quit.
    ///
    /// # Errors
    ///
    /// Returns the message of a failed action for the status line.
    fn main_key(&mut self, key: KeyCode) -> Result<bool> {
        use KeyCode::{Char, Enter, Esc, F};
        match key {
            Char('/') => self.prompt(
                "Search inventory",
                self.view.rules.query.clone(),
                Input::Search,
            ),
            Char('o') => self.prompt("Snapshots folder path", String::new(), Input::Folder),
            Char('p') => self.prompt("Extractor dump file path", String::new(), Input::Source),
            Char('a') => self.auto_detect()?,
            Char('r') | F(5) => self.refresh()?,
            Char('c') => {
                self.menu_selection = 0;
                self.screen = Screen::Categories;
            }
            Char('f' | 'S') => {
                let sort = key == Char('S');
                let name = if sort {
                    &self.view.rules.sort_character
                } else {
                    &self.view.rules.character
                };
                self.menu_selection = name
                    .as_ref()
                    .and_then(|name| {
                        self.data
                            .as_ref()?
                            .characters
                            .iter()
                            .position(|c| &c.name == name)
                    })
                    .map_or(0, |index| index + 1);
                self.screen = Screen::Characters { sort };
            }
            Char('!') => {
                let warnings = self
                    .data
                    .as_ref()
                    .map_or_else(String::new, |data| data.warnings.join("\n"));
                self.report("Folder warnings", warnings);
            }
            Char(' ') => {
                let index = self
                    .item_index()
                    .ok_or("Highlight an inventory row to select it.")?;
                if !self.selected_export.remove(&index) {
                    self.selected_export.insert(index);
                    self.export_selected = true;
                }
            }
            Char('A') => {
                let rows = self.rows.as_ref().ok_or("No inventory loaded.")?;
                self.selected_export
                    .extend(rows.matches.iter().map(|(_, index)| *index));
                self.export_selected = true;
            }
            Char('x') => {
                self.selected_export.clear();
                self.export_selected = false;
            }
            Char('z') => self.export_selected = !self.export_selected,
            Char('e' | 'E' | 'T') => {
                let format = match key {
                    Char('e') => ExportFormat::Csv,
                    Char('E') => ExportFormat::Json,
                    _ => ExportFormat::Txt,
                };
                if self.export_matches().next().is_none() {
                    return Err(
                        "No matching rows to export. Change the filters or export scope.".into(),
                    );
                }
                let title = if self.export_selected {
                    "Save selected rows to a new file"
                } else {
                    "Save filtered results to a new file"
                };
                self.prompt(
                    title,
                    format!("inventory.{}", format.extension()),
                    Input::Export(format),
                );
            }
            Char('b') => {
                self.folder()?;
                self.prompt(
                    "Back up to a new file",
                    "inventory.bfisbackup".into(),
                    Input::Backup,
                );
            }
            Char('u') => self.prompt("Backup file to restore", String::new(), Input::RestoreFile),
            Char('d') => self.remove()?,
            Char('w') => crate::wiki::open(
                self.item()
                    .and_then(|item| item.wiki_page)
                    .ok_or("Select an item with a verified wiki page.")?,
            )?,
            Char('i') => {
                let item = self.item().ok_or("Select an inventory item.")?;
                let text =
                    render::item_details(&self.view.rules, self.data.as_ref().unwrap(), item);
                self.report("Item details", text);
            }
            KeyCode::Left => {
                self.column_offset = self.column_offset.saturating_sub(1);
                return Ok(false);
            }
            KeyCode::Right => {
                let last = self.data.as_ref().map_or(0, |data| {
                    self.view.rules.names(data).len().saturating_sub(1)
                });
                self.column_offset = self.column_offset.saturating_add(1).min(last);
                return Ok(false);
            }
            Char('l') => self.view.rules.location = self.view.rules.location.next(),
            Char('s') => self.view.rules.sort = self.view.rules.sort.next(),
            Char('h') => self.view.rules.shared = !self.view.rules.shared,
            Char('g') => self.view.rules.legendary = !self.view.rules.legendary,
            Char('+') => self.view.collapsed.clear(),
            Char('-') => self.view.collapsed = (0..CATEGORIES.len()).collect(),
            Esc => self.view.rules.query.clear(),
            Enter if !self.view.characters_tab => {
                if let Some(Row::Group { category, .. }) = self
                    .rows
                    .as_ref()
                    .and_then(|rows| rows.visible.get(self.selection))
                {
                    if !self.view.collapsed.remove(category) {
                        self.view.collapsed.insert(*category);
                    }
                }
            }
            _ => return Ok(false),
        }
        self.update_rows();
        save_view(&self.view);
        Ok(false)
    }
}

/// Atomically writes `content` to `path`, refusing to overwrite an existing
/// file.
///
/// # Errors
///
/// Returns a message when the file exists or cannot be written.
fn write_new(path: &Path, content: &str) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|err| err.to_string())?;
    file.write_all(content.as_bytes())
        .map_err(|err| err.to_string())?;
    file.persist_noclobber(path)
        .map_err(|err| format!("Choose a new filename: {}", err.error))?;
    Ok(())
}

/// Largest prompt answer, in bytes, for typed and pasted input alike.
const MAX_INPUT_BYTES: usize = 16 * 1024;

/// Appends `character` to a prompt answer unless it is a control character
/// or would push the answer past [`MAX_INPUT_BYTES`].
///
/// Counting bytes rather than characters keeps multibyte text within the
/// same memory bound as ASCII.
fn push_input(text: &mut String, character: char) {
    if !character.is_control() && text.len() + character.len_utf8() <= MAX_INPUT_BYTES {
        text.push(character);
    }
}

/// Returns the path of the persisted terminal view.
fn view_file() -> Option<PathBuf> {
    settings::config_dir().map(|folder| folder.join("terminal-view.json"))
}

/// Loads the persisted view, or defaults when it is missing or invalid.
fn load_view() -> View {
    view_file()
        .and_then(|file| fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Saves the view atomically; failures are ignored because the view is a convenience.
fn save_view(view: &View) {
    let Some(path) = view_file() else { return };
    let Some(folder) = path.parent() else { return };
    if fs::create_dir_all(folder).is_err() {
        return;
    }
    if let Ok(mut file) = tempfile::NamedTempFile::new_in(folder) {
        if serde_json::to_writer(&mut file, view).is_ok() && file.write_all(b"\r\n").is_ok() {
            let _ = file.persist(path);
        }
    }
}

/// Guard that disables bracketed paste when dropped.
struct PasteMode;

impl Drop for PasteMode {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableBracketedPaste);
    }
}

/// Runs the terminal client.
///
/// Flags print the version, About report, system report, diagnostic log, or
/// help and exit. Without flags, both standard input and output must be
/// terminals; the single-instance lock is then held until exit and the
/// terminal is restored even if the event loop fails.
///
/// # Errors
///
/// Returns a message for an unknown flag, a non-terminal, a held instance
/// lock, or a terminal I/O failure.
pub fn run() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => {
            println!("b-for-item-search-tui {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--system-info") => {
            println!("{}", render::clean_text(&diagnostics::system_info()));
            return Ok(());
        }
        Some("--diagnostics") => {
            print!("{}", render::clean_text(&diagnostics::read_log()));
            return Ok(());
        }
        Some("--about") => {
            println!("{}", render::clean_text(&diagnostics::build_info()));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!("b-for-item-search-tui [--version | --about | --system-info | --diagnostics]\n\n{HELP}");
            return Ok(());
        }
        Some(_) => {
            return Err("Use --help for terminal controls, or run without arguments.".into())
        }
        None => (),
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(
            "Open a terminal to run the interactive build. Use --help for controls.".into(),
        );
    }
    let _instance = settings::lock_instance()?;
    let result = run_terminal();
    ratatui::restore();
    result
}

/// Initializes the terminal and runs the event loop until quit.
///
/// Pasted text goes into an open prompt through [`push_input`], under the
/// same rules as typed input.
///
/// # Errors
///
/// Returns a message when terminal setup, drawing, or event reading fails.
fn run_terminal() -> Result<()> {
    let mut terminal = ratatui::try_init().map_err(|err| err.to_string())?;
    let _ = execute!(io::stdout(), EnableBracketedPaste);
    let _paste = PasteMode;
    let mut app = App::new();
    loop {
        terminal
            .draw(|frame| render::draw(frame, &app))
            .map_err(|err| err.to_string())?;
        match event::read().map_err(|err| err.to_string())? {
            Event::Key(key) => match app.key(key) {
                Ok(true) => return Ok(()),
                Ok(false) => (),
                Err(error) => app.status = error,
            },
            Event::Paste(paste) => {
                if let Some(Modal::Input { text, .. }) = &mut app.modal {
                    for character in paste.chars() {
                        push_input(text, character);
                    }
                }
            }
            _ => (),
        }
    }
}

/// Unit tests for terminal prompt input.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards the shared byte cap for multibyte input and control-character removal.
    #[test]
    fn prompt_input_is_capped_in_bytes() {
        let mut text = String::new();
        for character in "é\u{7}".repeat(MAX_INPUT_BYTES).chars() {
            push_input(&mut text, character);
        }
        assert_eq!(text.len(), MAX_INPUT_BYTES);
        assert!(text.chars().all(|character| character == 'é'));
        push_input(&mut text, 'a');
        assert_eq!(text.len(), MAX_INPUT_BYTES);
    }
}
