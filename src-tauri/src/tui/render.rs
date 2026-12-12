//! Terminal drawing for the TUI.
//!
//! Every frame is drawn from [`App`] state alone. Dump text is untrusted, so
//! everything shown passes through [`clean_text`] or [`oneline`] to strip
//! control characters and bidirectional overrides that could rewrite the
//! terminal or disguise text.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Row as TableRow, Table, Wrap};
use ratatui::Frame;

use super::view::Row;
use super::{App, Modal, Screen};
use crate::inventory::model::{Comparison, ItemRow};
use crate::inventory::view::{Location, Query, CATEGORIES};

// Brahmin family palette, from b_for_brahmin_bot/src/theme.py (see ui/style.css).
/// Titles, highlights, and the selection background.
const ACCENT: Color = Color::Rgb(0xF4, 0xA3, 0xBE);
/// Text on the accent-colored selection.
const INK: Color = Color::Rgb(0x2B, 0x0F, 0x1C);
/// Secondary text such as the key hints.
const DIM: Color = Color::Rgb(0xBD, 0xA3, 0xAD);
/// Panel outlines.
const BOX: Color = Color::Rgb(0x9A, 0x5C, 0x72);
/// Window background.
const BACKGROUND: Color = Color::Rgb(0x19, 0x12, 0x16);
/// Primary text.
const TEXT: Color = Color::Rgb(0xF7, 0xE8, 0xEC);

/// A titled box with a visible outline and the title in the accent color.
fn panel<'a>() -> Block<'a> {
    Block::bordered()
        .border_style(Style::default().fg(BOX))
        .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
}

/// Returns whether `ch` is safe to print: not a control character and not a
/// bidirectional embedding, override, or isolate (U+202A–U+202E,
/// U+2066–U+2069).
fn safe_char(ch: char) -> bool {
    !ch.is_control() && !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Replaces unsafe characters with spaces, keeping newlines.
pub fn clean_text(text: &str) -> String {
    text.chars()
        .map(|ch| if safe_char(ch) || ch == '\n' { ch } else { ' ' })
        .collect()
}

/// Replaces unsafe characters, including newlines, with spaces.
fn oneline(text: &str) -> String {
    text.chars()
        .map(|ch| if safe_char(ch) { ch } else { ' ' })
        .collect()
}

/// Style of the highlighted row.
fn selected() -> Style {
    Style::default()
        .fg(INK)
        .bg(ACCENT)
        .add_modifier(Modifier::BOLD)
}

/// Draws the whole window: header, current screen, status line, key hints,
/// and any open modal.
///
/// Below 38 × 16 cells only a resize hint is drawn; the badge appears from
/// 52 × 18.
pub fn draw(frame: &mut Frame<'_>, app: &App) {
    let area = frame.area();
    frame.render_widget(
        Block::new().style(Style::default().fg(TEXT).bg(BACKGROUND)),
        area,
    );
    if area.width < 38 || area.height < 16 {
        frame.render_widget(
            Paragraph::new("Resize to at least 38 × 16. Press q to quit.")
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    let show_badge = area.width >= 52 && area.height >= 18;
    let [header, main, status, footer] = Layout::vertical([
        Constraint::Length(if show_badge { 5 } else { 4 }),
        Constraint::Min(5),
        Constraint::Length(2),
        Constraint::Length(2),
    ])
    .areas(area);
    let folder = app.folder.as_ref().map_or_else(
        || "Choose a snapshots folder with o".into(),
        |path| format!("Folder: {}", path.display()),
    );
    frame.render_widget(
        Paragraph::new(header_lines(&folder, &app.source, show_badge)).block(panel().title(
            Span::styled(
                " B for Brahmin Item Search ",
                Style::default().fg(ACCENT).bold(),
            ),
        )),
        header,
    );

    let keys = match &app.screen {
        Screen::Main if app.view.characters_tab => {
            characters(frame, main, app);
            "Tab Inventory   ↑↓ Select   d Remove   b Backup   u Restore   F5 Refresh   F1 Help   F2 About"
        }
        Screen::Main => {
            inventory(frame, main, app);
            "Tab Characters   / Search   Space Select   z Export scope   e/E/T Export   F5 Refresh   F1 Help"
        }
        Screen::Categories => {
            let labels = CATEGORIES
                .iter()
                .enumerate()
                .map(|(index, (_, label))| {
                    format!(
                        "[{}] {label}",
                        if app.view.rules.hidden.contains(&index) {
                            ' '
                        } else {
                            'x'
                        }
                    )
                })
                .collect();
            menu(frame, main, "Categories", labels, app.menu_selection);
            "↑↓ Select   Space Toggle   o Only this category   a Show all   Esc Return"
        }
        Screen::Characters { sort } => {
            let mut labels = vec![if *sort {
                "Sort by name".into()
            } else {
                "All characters".into()
            }];
            if let Some(data) = &app.data {
                labels.extend(
                    data.characters
                        .iter()
                        .map(|character| oneline(&character.name)),
                );
            }
            menu(
                frame,
                main,
                if *sort {
                    "Sort by character quantity"
                } else {
                    "Filter by character"
                },
                labels,
                app.menu_selection,
            );
            "↑↓ Select   Enter Apply   Esc Return"
        }
        Screen::Text { title, text } => {
            let sanitized = clean_text(text);
            let text = if sanitized.is_empty() {
                "No entries.".into()
            } else {
                sanitized
                    .lines()
                    .skip(app.menu_selection)
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            frame.render_widget(
                Paragraph::new(text)
                    .wrap(Wrap { trim: false })
                    .block(panel().title(*title)),
                main,
            );
            "↑↓ Scroll   e Save report   v Toggle verbose import logging   Esc Return"
        }
    };
    let status_text = if app.status.is_empty() {
        format!(
            "{} matching items  •  {}  •  {}{}{}",
            app.rows.as_ref().map_or(0, |rows| rows.matches.len()),
            app.view.rules.location.label(),
            app.view.rules.sort.label(),
            if app.view.rules.shared {
                "  •  shared"
            } else {
                ""
            },
            if app.view.rules.legendary {
                "  •  legendary"
            } else {
                ""
            },
        )
    } else {
        oneline(&app.status)
    };
    let status_text = if matches!(app.screen, Screen::Main) && !app.view.characters_tab {
        let scope = if app.export_selected {
            "selected"
        } else {
            "filtered"
        };
        format!("{status_text}\nExport {scope}: {} rows", app.export_count())
    } else {
        status_text
    };
    frame.render_widget(
        Paragraph::new(status_text).wrap(Wrap { trim: true }),
        status,
    );
    frame.render_widget(
        Paragraph::new(keys)
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(DIM)),
        footer,
    );

    if let Some(modal) = &app.modal {
        let width = area.width.saturating_sub(4).min(96);
        let height = match modal {
            Modal::Input { .. } => 5,
            Modal::Confirm { .. } => 8.min(area.height),
        };
        let dialog = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        frame.render_widget(Clear, dialog);
        let (title, message, hint) = match modal {
            Modal::Input { title, text, .. } => {
                let tail = text
                    .chars()
                    .rev()
                    .take(usize::from(width.saturating_sub(4)))
                    .collect::<Vec<_>>();
                let tail = tail.into_iter().rev().collect::<String>();
                (
                    *title,
                    format!("{}▏", oneline(&tail)),
                    "Enter Apply · Ctrl+U Clear · Esc Cancel",
                )
            }
            Modal::Confirm { message, .. } => {
                ("Confirm", oneline(message), "y Confirm · n or Esc Cancel")
            }
        };
        let block = panel().title(Span::styled(title, Style::default().fg(ACCENT).bold()));
        let inside = block.inner(dialog);
        frame.render_widget(block, dialog);
        let [body, hint_area] =
            Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inside);
        frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: true }), body);
        frame.render_widget(
            Paragraph::new(hint).style(Style::default().fg(DIM)),
            hint_area,
        );
    }
}

/// Returns the header lines: the folder and source labels, prefixed by the
/// brahmin badge when `show_badge` is set.
///
/// The badge art is a grid of color letters; each pair of art rows becomes
/// one terminal line using half-block characters.
fn header_lines(folder: &str, source: &str, show_badge: bool) -> Vec<Line<'static>> {
    let labels = [oneline(folder), oneline(source)];
    if !show_badge {
        return labels.into_iter().map(Line::from).collect();
    }
    const ART: &str = include_str!("../../../ui/brand/brahmin-terminal-badge.txt");
    let rows: Vec<_> = ART.lines().map(str::as_bytes).collect();
    let color = |pixel| match pixel {
        b'H' => Some(Color::LightMagenta),
        b'E' => Some(Color::DarkGray),
        b'M' => Some(Color::White),
        b'R' => Some(Color::Magenta),
        b'T' => Some(Color::Cyan),
        _ => None,
    };
    rows.as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .map(|(row, pair)| {
            let mut spans: Vec<_> = pair[0]
                .iter()
                .zip(pair[1])
                .map(|(&top, &bottom)| match (color(top), color(bottom)) {
                    (Some(fg), Some(bg)) => Span::styled("▀", Style::default().fg(fg).bg(bg)),
                    (Some(fg), None) => Span::styled("▀", Style::default().fg(fg)),
                    (None, Some(fg)) => Span::styled("▄", Style::default().fg(fg)),
                    (None, None) => Span::raw(" "),
                })
                .collect();
            if let Some(label) = labels.get(row) {
                spans.push(Span::raw(format!("  {label}")));
            }
            Line::from(spans)
        })
        .collect()
}

/// Draws a titled list with `selection` highlighted and kept in view.
fn menu(frame: &mut Frame<'_>, area: Rect, title: &str, labels: Vec<String>, selection: usize) {
    let height = usize::from(area.height.saturating_sub(2)).max(1);
    let start = selection.saturating_sub(height - 1);
    let lines: Vec<_> = labels
        .into_iter()
        .enumerate()
        .skip(start)
        .take(height)
        .map(|(index, label)| {
            let marker = if index == selection { "› " } else { "  " };
            let line = Line::from(format!("{marker}{label}"));
            if index == selection {
                line.style(selected())
            } else {
                line
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines).block(panel().title(title)), area);
}

/// Draws the Characters tab: one row per character with its snapshot details.
fn characters(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let Some(data) = &app.data else {
        menu(
            frame,
            area,
            "Characters",
            vec!["No character dumps loaded.".into()],
            0,
        );
        return;
    };
    if data.characters.is_empty() {
        menu(
            frame,
            area,
            "Characters",
            vec!["No character dumps loaded.".into()],
            0,
        );
        return;
    }
    let height = usize::from(area.height.saturating_sub(3)).max(1);
    let start = app.selection.saturating_sub(height - 1);
    let rows = data
        .characters
        .iter()
        .enumerate()
        .skip(start)
        .take(height)
        .map(|(index, c)| {
            let stamp = c
                .updated_unix_ms
                .and_then(|ms| {
                    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).ok()
                })
                .map_or_else(
                    || "Unknown".into(),
                    |date| {
                        format!(
                            "{} {:02}:{:02} UTC",
                            date.date(),
                            date.hour(),
                            date.minute()
                        )
                    },
                );
            let row = TableRow::new([
                oneline(&c.name),
                c.level.map_or_else(|| "—".into(), |n| n.to_string()),
                if c.managed { "Imported" } else { "Saved file" }.into(),
                stamp,
            ]);
            if index == app.selection {
                row.style(selected())
            } else {
                row
            }
        });
    let table = Table::new(
        rows,
        [
            Constraint::Fill(1),
            Constraint::Length(5),
            Constraint::Length(10),
            Constraint::Length(if area.width >= 60 { 20 } else { 10 }),
        ],
    )
    .header(
        TableRow::new(["Character", "Level", "Snapshot", "Updated"]).style(Style::default().bold()),
    )
    .block(panel().title("Characters"));
    frame.render_widget(table, area);
}

/// Draws the Inventory tab: the grouped table, scrolled to keep the
/// selection visible, with as many character columns as fit from
/// `column_offset`, plus a one-line summary of the highlighted item.
fn inventory(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let (Some(data), Some(rows)) = (&app.data, &app.rows) else {
        menu(
            frame,
            area,
            "Inventory",
            vec!["No inventory loaded.".into()],
            0,
        );
        return;
    };
    let query = if app.view.rules.query.is_empty() {
        String::new()
    } else {
        format!(" · {}", oneline(&app.view.rules.query))
    };
    let filter = app
        .view
        .rules
        .character
        .as_deref()
        .map_or_else(String::new, |name| format!(" · {}", oneline(name)));
    let title = format!("Inventory{filter}{query}");
    if rows.visible.is_empty() {
        menu(frame, area, &title, vec!["No matching items.".into()], 0);
        return;
    }
    let [table_area, detail_area] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(3)]).areas(area);
    let names = app.view.rules.names(data);
    let max_columns = usize::from(table_area.width.saturating_sub(34) / 14);
    let names = names
        .iter()
        .skip(app.column_offset)
        .take(max_columns)
        .copied()
        .collect::<Vec<_>>();
    let height = usize::from(table_area.height.saturating_sub(3)).max(1);
    let start = app.selection.saturating_sub(height - 1);
    let rows = rows
        .visible
        .iter()
        .enumerate()
        .skip(start)
        .take(height)
        .map(|(index, row)| {
            let selected_line = index == app.selection;
            match row {
                Row::Group {
                    category,
                    quantity,
                    count,
                } => {
                    let arrow = if app.view.collapsed.contains(category) {
                        '▸'
                    } else {
                        '▾'
                    };
                    let label = format!("{arrow} {} ({count})", CATEGORIES[*category].1);
                    let style = if selected_line {
                        selected()
                    } else {
                        Style::default().fg(ACCENT).bold()
                    };
                    TableRow::new([label, quantity.to_string()]).style(style)
                }
                Row::Item(item_id) => {
                    let item = &data.items[*item_id];
                    let mut name = oneline(&item.name);
                    if let Some(stars) = item.stars.filter(|stars| *stars > 0) {
                        name.push_str(&format!(" · {stars}★"));
                    }
                    let mark = if app.selected_export.contains(item_id) {
                        "[x]"
                    } else {
                        "[ ]"
                    };
                    let mut cells = vec![
                        format!("{mark} {name}"),
                        app.view.rules.total(item).to_string(),
                    ];
                    cells.extend(
                        names
                            .iter()
                            .map(|name| app.view.rules.holding(item, name).to_string()),
                    );
                    let row = TableRow::new(cells);
                    if selected_line {
                        row.style(selected())
                    } else {
                        row
                    }
                }
            }
        });
    let mut headings = vec!["Item".into(), "Total".into()];
    headings.extend(names.iter().map(|name| oneline(name)));
    let widths = [Constraint::Fill(1), Constraint::Length(8)]
        .into_iter()
        .chain(std::iter::repeat_n(Constraint::Length(13), names.len()));
    let table = Table::new(rows, widths)
        .header(TableRow::new(headings).style(Style::default().bold()))
        .block(panel().title(title));
    frame.render_widget(table, table_area);
    let detail = app.item().map_or_else(
        || "Enter Collapse / expand category · ←/→ Character columns".into(),
        |item| {
            format!(
                "{} · i Details · w Wiki",
                item_details(&app.view.rules, data, item)
                    .lines()
                    .next()
                    .unwrap_or_default()
            )
        },
    );
    frame.render_widget(
        Paragraph::new(oneline(&detail)).wrap(Wrap { trim: true }),
        detail_area,
    );
}

/// Returns a multi-line description of `item` under `view`: name, stars,
/// level, total, effects, and per-character quantities.
///
/// The result contains raw dump text; callers sanitize it before display.
pub fn item_details(view: &Query, data: &Comparison, item: &ItemRow) -> String {
    let mut header = item.name.clone();
    if let Some(stars) = item.stars {
        header.push_str(&format!(" · {stars}★"));
    }
    if let Some(level) = item.item_level {
        header.push_str(&format!(" · Lv {level}"));
    }
    header.push_str(&format!(" · {} total", view.total(item)));
    let mut lines = vec![header];
    lines.extend(item.effects.iter().cloned());
    for name in view.names(data) {
        let holding = item.holdings.get(name).copied().unwrap_or_default();
        let count = view.location.count(holding);
        if matches!(view.location, Location::Both) {
            lines.push(format!(
                "{name}: {count} ({} inventory, {} stash)",
                holding.inventory, holding.stash
            ));
        } else {
            lines.push(format!("{name}: {count} {}", view.location.label()));
        }
    }
    if item.wiki_page.is_some() {
        lines.push("Verified Fallout Wiki page available (w from Inventory)".into());
    }
    lines.join("\n")
}

/// Unit tests for display sanitizing.
#[cfg(test)]
mod tests {
    /// Guards removal of escape sequences and bidirectional overrides.
    #[test]
    fn strips_terminal_controls_from_untrusted_display() {
        assert_eq!(
            super::clean_text("One\x1b]52;c;foo\x07\nTwo\u{202e}"),
            "One ]52;c;foo \nTwo "
        );
    }
}
