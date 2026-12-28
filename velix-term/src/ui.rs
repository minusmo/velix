use ratatui::layout::{Constraint, Direction as LayoutDir, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap};
use ratatui::Frame;
use velix_core::{DiskStatus, movement, search, DiagnosticSeverity, Document, HighlightSpan};
use velix_vim::Mode;

use crate::app::{App, SplitAxis};
use crate::config::ExplorerPosition;
use crate::explorer::ExplorerPrompt;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    // Base background fill
    frame.render_widget(
        Block::default().style(Style::default().bg(app.theme.bg).fg(app.theme.fg)),
        area,
    );

    if area.height < 3 {
        return;
    }

    let chunks = Layout::default()
        .direction(LayoutDir::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);

    let editor_area = chunks[0];
    let status_area = chunks[1];
    let cmd_area = chunks[2];

    let panes_area = if app.explorer_open && app.explorer.is_some() && editor_area.width >= 16 {
        let desired = app.explorer.as_ref().map(|e| e.width).unwrap_or(32);
        let max_w = (editor_area.width / 2).max(12);
        let sidebar_w = desired.min(max_w).min(editor_area.width.saturating_sub(4));
        let (explorer_rect, panes_rect) = match app.options.explorer_position {
            ExplorerPosition::Left => {
                let cols = Layout::default()
                    .direction(LayoutDir::Horizontal)
                    .constraints([Constraint::Length(sidebar_w), Constraint::Min(1)])
                    .split(editor_area);
                (cols[0], cols[1])
            }
            ExplorerPosition::Right => {
                let cols = Layout::default()
                    .direction(LayoutDir::Horizontal)
                    .constraints([Constraint::Min(1), Constraint::Length(sidebar_w)])
                    .split(editor_area);
                (cols[1], cols[0])
            }
        };
        if let Some(ex) = app.explorer.as_mut() {
            ex.last_height = explorer_rect.height.saturating_sub(2) as usize;
            ex.ensure_visible();
        }
        render_explorer(frame, app, explorer_rect);
        panes_rect
    } else {
        editor_area
    };

    // Render panes (supports vertical/horizontal splits)
    let pane_count = app.panes.len().max(1);
    let constraints: Vec<Constraint> = (0..pane_count)
        .map(|_| Constraint::Ratio(1, pane_count as u32))
        .collect();
    let split_dir = match app.split_axis {
        SplitAxis::Vertical => LayoutDir::Horizontal,
        SplitAxis::Horizontal => LayoutDir::Vertical,
    };
    let pane_areas = Layout::default()
        .direction(split_dir)
        .constraints(constraints)
        .split(panes_area);

    let mut active_cursor_pos: Option<(u16, u16)> = None;
    for (idx, &rect) in pane_areas.iter().enumerate() {
        app.panes[idx].last_height = rect.height as usize;
        app.ensure_cursor_visible(idx);
        if let Some(pos) = render_pane(frame, app, idx, rect) {
            active_cursor_pos = Some(pos);
        }
    }

    render_statusline(frame, app, status_area);
    render_command_bar(frame, app, cmd_area);

    // Floating overlays
    if !(app.explorer_open && app.explorer_focused) {
        if let Some((title, hints)) = app.vim.which_key_hints() {
            render_which_key(frame, app, editor_area, title, &hints);
        }
    }
    if let Some(hover) = &app.hover_popup {
        render_hover_popup(frame, app, panes_area, hover);
    }
    if app.completion_popup.is_some() {
        render_completion_popup(frame, app, panes_area);
    }
    if app.picker.is_some() {
        render_picker_modal(frame, app, area);
    }
    if app.help_popup {
        render_help_modal(frame, app, area);
    }

    // Show the native terminal cursor (SteadyBar in Insert, SteadyUnderScore in Replace)
    // at the primary cursor so Insert mode after `o`/`O` is always unmistakable and IME tracks it.
    if app.picker.is_none()
        && !app.help_popup
        && !(app.explorer_open && app.explorer_focused)
        && matches!(app.vim.mode, Mode::Insert | Mode::Replace)
    {
        if let Some((cx, cy)) = active_cursor_pos {
            frame.set_cursor_position((cx, cy));
        }
    }
}

fn render_explorer(frame: &mut Frame, app: &App, area: Rect) {
    if area.width < 4 || area.height < 3 {
        return;
    }
    let Some(ex) = &app.explorer else {
        return;
    };

    let mut title = format!(" {} ", ex.root_label());
    if ex.show_hidden {
        title.push_str("[H] ");
    }
    if !ex.filter.trim().is_empty() {
        title.push_str(&format!("/{}/ ", ex.filter));
    }

    let border_color = if app.explorer_focused {
        app.theme.accent
    } else {
        app.theme.border
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(app.theme.surface).fg(app.theme.fg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if ex.entries.is_empty() {
        let empty_label = if ex.filter.trim().is_empty() {
            "  (empty)"
        } else {
            "  (no matches)"
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                empty_label,
                Style::default().fg(app.theme.muted),
            )))
            .style(Style::default().bg(app.theme.surface)),
            inner,
        );
        return;
    }

    let active_path = app.active_doc().path.as_deref();
    let visible_rows = inner.height as usize;
    let items: Vec<ListItem<'static>> = ex
        .entries
        .iter()
        .enumerate()
        .skip(ex.scroll_row)
        .take(visible_rows)
        .map(|(idx, entry)| {
            let is_selected = idx == ex.selected;
            let is_active_file = !entry.is_dir && active_path == Some(entry.path.as_path());
            let is_modified = !entry.is_dir
                && app
                    .documents
                    .iter()
                    .any(|d| d.path.as_deref() == Some(entry.path.as_path()) && d.is_modified());

            let row_bg = if is_selected {
                if app.explorer_focused {
                    app.theme.selection_bg
                } else {
                    app.theme.cursor_line_bg
                }
            } else {
                app.theme.surface
            };

            let mut spans: Vec<Span<'static>> = Vec::new();
            if entry.depth > 0 {
                spans.push(Span::styled(
                    "│ ".repeat(entry.depth),
                    Style::default().fg(app.theme.gutter_fg).bg(row_bg),
                ));
            }

            let (icon, icon_color) = if entry.is_dir {
                let glyph = if entry.expanded { "▾ " } else { "▸ " };
                (glyph, app.theme.accent)
            } else if is_active_file {
                ("• ", app.theme.accent)
            } else {
                ("  ", app.theme.muted)
            };
            spans.push(Span::styled(
                icon.to_string(),
                Style::default().fg(icon_color).bg(row_bg),
            ));

            let mut label = if entry.is_dir {
                format!("{}/", entry.name)
            } else {
                entry.name.clone()
            };
            if entry.is_symlink {
                label.push('@');
            }
            if is_modified {
                label.push_str(" [+]");
            }

            let mut name_style = if entry.is_dir {
                Style::default()
                    .fg(app.theme.syn_keyword)
                    .bg(row_bg)
                    .add_modifier(Modifier::BOLD)
            } else if is_active_file {
                Style::default()
                    .fg(app.theme.accent)
                    .bg(row_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.fg).bg(row_bg)
            };
            if is_selected && app.explorer_focused {
                name_style = name_style.fg(app.theme.accent).add_modifier(Modifier::BOLD);
            }

            spans.push(Span::styled(label, name_style));
            ListItem::new(Line::from(spans)).style(Style::default().bg(row_bg))
        })
        .collect();

    frame.render_widget(
        List::new(items).style(Style::default().bg(app.theme.surface)),
        inner,
    );
}

fn primary_cursor_pos_and_line(doc: &Document, mode: Mode) -> (usize, usize) {
    let len = doc.text.len_chars();
    let pos = if matches!(mode, Mode::Insert | Mode::Replace) {
        doc.selection.primary().head.min(len)
    } else {
        doc.selection.primary().cursor(doc.text.slice(..))
    };
    let line = if len == 0 {
        0
    } else {
        doc.text.char_to_line(pos)
    };
    (pos, line)
}

fn render_pane(frame: &mut Frame, app: &App, pane_idx: usize, area: Rect) -> Option<(u16, u16)> {
    let pane = &app.panes[pane_idx];
    let is_active = pane_idx == app.active_pane && !(app.explorer_open && app.explorer_focused);
    let doc = app.doc_by_id(pane.doc_id)?;

    // Optional left border between vertical splits
    let inner = if app.panes.len() > 1 {
        let title = format!(
            " {}{} ",
            doc.display_name(),
            if doc.is_modified() { " [+]" } else { "" }
        );
        let border_color = if is_active {
            app.theme.accent
        } else {
            app.theme.border
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(Style::default().fg(border_color))
            .style(Style::default().bg(app.theme.bg));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        inner
    } else {
        area
    };

    if inner.height == 0 || inner.width == 0 {
        return None;
    }

    // Empty unnamed scratch buffer welcome hint
    if doc.path.is_none() && doc.text.len_chars() == 0 && app.vim.mode == Mode::Normal {
        render_welcome_screen(frame, app, inner);
        return None;
    }

    let slice = doc.text.slice(..);
    let len = doc.text.len_chars();
    let (_, primary_line) = primary_cursor_pos_and_line(doc, app.vim.mode);
    let max_cursor_line = doc
        .selection
        .ranges()
        .iter()
        .map(|r| {
            let cur = if matches!(app.vim.mode, Mode::Insert | Mode::Replace) {
                r.head.min(len)
            } else {
                r.cursor(slice)
            };
            if len == 0 {
                0
            } else {
                doc.text.char_to_line(cur)
            }
        })
        .max()
        .unwrap_or(primary_line);

    let total_lines = movement::effective_line_count(slice)
        .max(max_cursor_line + 1)
        .min(doc.text.len_lines().max(1));
    let visible_rows = inner.height as usize;
    let start_line = pane.scroll_row.min(total_lines.saturating_sub(1));
    let end_line = (start_line + visible_rows).min(total_lines);

    // Viewport-scoped Tree-sitter syntax highlight spans (fast O(viewport)!)
    let vp_start_byte = doc.text.line_to_byte(start_line);
    let vp_end_byte = if end_line < doc.text.len_lines() {
        doc.text.line_to_byte(end_line)
    } else {
        doc.text.len_bytes()
    };
    let hl_spans: Vec<HighlightSpan> = doc
        .syntax
        .as_ref()
        .map(|s| s.highlight_range(&doc.text, vp_start_byte, vp_end_byte))
        .unwrap_or_default();

    // Active search matches (if highlight active)
    let search_matches: Vec<(usize, usize)> =
        if app.vim.search_highlight_active && !app.vim.last_search.is_empty() {
            search::find_all_matches(slice, &app.vim.last_search)
        } else {
            Vec::new()
        };

    let gutter_digits = total_lines.to_string().len().max(3);
    let gutter_width = if app.options.number || app.options.relativenumber {
        gutter_digits + 3 // diagnostic sign + space + number + space
    } else {
        2
    };

    let mut rendered_lines: Vec<Line<'static>> = Vec::with_capacity(visible_rows);
    let mut primary_screen_pos: Option<(u16, u16)> = None;

    for row_offset in 0..visible_rows {
        let line_idx = start_line + row_offset;
        if line_idx >= total_lines {
            rendered_lines.push(Line::from(Span::styled(
                format!("{:>width$}", "~", width = gutter_width.saturating_sub(1)),
                Style::default().fg(app.theme.gutter_fg),
            )));
            continue;
        }

        let is_cursor_line = is_active && line_idx == primary_line;
        let line_bg = if is_cursor_line {
            app.theme.cursor_line_bg
        } else {
            app.theme.bg
        };

        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut screen_col = 0usize;

        // 1. Gutter: diagnostic icon + line number
        let line_diag = doc
            .diagnostics
            .iter()
            .filter(|d| d.start_line == line_idx)
            .min_by_key(|d| match d.severity {
                DiagnosticSeverity::Error => 0,
                DiagnosticSeverity::Warning => 1,
                DiagnosticSeverity::Info => 2,
                DiagnosticSeverity::Hint => 3,
            });

        let (diag_icon, diag_color) = match line_diag.map(|d| d.severity) {
            Some(DiagnosticSeverity::Error) => ("●", app.theme.diag_error),
            Some(DiagnosticSeverity::Warning) => ("▲", app.theme.diag_warn),
            Some(DiagnosticSeverity::Info | DiagnosticSeverity::Hint) => ("ℹ", app.theme.diag_info),
            None => (" ", app.theme.gutter_fg),
        };
        let diag_span = Span::styled(
            diag_icon.to_string(),
            Style::default().fg(diag_color).bg(app.theme.bg),
        );
        screen_col += diag_span.width();
        spans.push(diag_span);

        if app.options.number || app.options.relativenumber {
            let num = if app.options.relativenumber && line_idx != primary_line {
                line_idx.abs_diff(primary_line)
            } else {
                line_idx + 1
            };
            let num_style = if is_cursor_line {
                Style::default()
                    .fg(app.theme.gutter_active_fg)
                    .bg(app.theme.bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.gutter_fg).bg(app.theme.bg)
            };
            let num_span = Span::styled(
                format!("{:>width$} ", num, width = gutter_digits + 1),
                num_style,
            );
            screen_col += num_span.width();
            spans.push(num_span);
        } else {
            let pad_span = Span::raw(" ");
            screen_col += pad_span.width();
            spans.push(pad_span);
        }

        // 2. Code characters with Tree-sitter syntax + search highlight + multi-cursor selections
        let line_start_char = doc.text.line_to_char(line_idx);
        let line_len = movement::line_len_no_newline(slice, line_idx);

        // Render each char (handling cursor at EOL for Insert mode / empty line)
        let mut hl_cursor = 0usize;
        for col in 0..=line_len {
            let char_idx = line_start_char + col;
            let is_eol_cell = col == line_len;

            // Check cursor/selection membership across ALL Helix cursors!
            let (is_primary_cur, is_secondary_cur, is_selected) =
                classify_char_selection(doc, char_idx, is_eol_cell, app.vim.mode);

            if is_eol_cell && !is_primary_cur && !is_secondary_cur && !is_selected {
                break;
            }

            let ch = if is_eol_cell {
                ' '
            } else {
                let raw = doc.text.char(char_idx);
                if raw == '\t' {
                    ' '
                } else {
                    raw
                }
            };

            let mut style = Style::default().fg(app.theme.fg).bg(line_bg);

            // Apply Tree-sitter highlight
            if !is_eol_cell {
                let byte_idx = doc.text.char_to_byte(char_idx);
                while hl_cursor < hl_spans.len() && hl_spans[hl_cursor].end_byte <= byte_idx {
                    hl_cursor += 1;
                }
                for sp in &hl_spans[hl_cursor..] {
                    if sp.start_byte > byte_idx {
                        break;
                    }
                    if byte_idx >= sp.start_byte && byte_idx < sp.end_byte {
                        style = app.theme.highlight_style(sp.kind).bg(line_bg);
                    }
                }
            }

            // Search match highlight
            if !is_eol_cell
                && search_matches
                    .iter()
                    .any(|&(a, b)| char_idx >= a && char_idx < b)
            {
                style = Style::default()
                    .fg(app.theme.search_match_fg)
                    .bg(app.theme.search_match_bg)
                    .add_modifier(Modifier::BOLD);
            }

            // Selection / Multi-cursor highlight
            if is_selected {
                style = style.bg(app.theme.selection_bg);
            }
            if is_active && is_primary_cur {
                style = app.theme.primary_cursor_style(app.vim.mode);
                if screen_col < inner.width as usize {
                    primary_screen_pos =
                        Some((inner.x + screen_col as u16, inner.y + row_offset as u16));
                }
            } else if is_active && is_secondary_cur {
                style = Style::default()
                    .fg(app.theme.secondary_cursor_fg)
                    .bg(app.theme.secondary_cursor_bg)
                    .add_modifier(Modifier::BOLD);
            }

            let span = Span::styled(ch.to_string(), style);
            screen_col += span.width();
            spans.push(span);
        }

        // 3. Inline diagnostic virtual text (Helix style!)
        if app.options.inline_diagnostics {
            if let Some(d) = line_diag {
                let diag_text = Span::styled(
                    format!("   ● {}", d.message),
                    Style::default()
                        .fg(diag_color)
                        .bg(line_bg)
                        .add_modifier(Modifier::ITALIC),
                );
                screen_col += diag_text.width();
                spans.push(diag_text);
            }
        }

        // Fill the remaining width of the active cursor line so empty/new lines
        // opened via `o`/`O` are clearly highlighted across the entire pane.
        if is_cursor_line && screen_col < inner.width as usize {
            spans.push(Span::styled(
                " ".repeat(inner.width as usize - screen_col),
                Style::default().bg(line_bg),
            ));
        }

        rendered_lines.push(Line::from(spans));
    }

    frame.render_widget(
        Paragraph::new(rendered_lines).style(Style::default().bg(app.theme.bg)),
        inner,
    );
    primary_screen_pos
}

fn classify_char_selection(
    doc: &Document,
    char_idx: usize,
    is_eol_cell: bool,
    mode: Mode,
) -> (bool, bool, bool) {
    let slice = doc.text.slice(..);
    let mut is_primary_cur = false;
    let mut is_secondary_cur = false;
    let mut is_selected = false;

    for (idx, r) in doc.selection.ranges().iter().enumerate() {
        let cur = if mode == Mode::Insert || mode == Mode::Replace {
            r.head.min(slice.len_chars())
        } else {
            r.cursor(slice)
        };
        if char_idx == cur {
            if idx == doc.selection.primary_index() {
                is_primary_cur = true;
            } else {
                is_secondary_cur = true;
            }
        }
        if !r.is_empty() && !is_eol_cell && char_idx >= r.from() && char_idx < r.to() {
            is_selected = true;
        }
    }
    (is_primary_cur, is_secondary_cur, is_selected)
}

fn render_welcome_screen(frame: &mut Frame, app: &App, area: Rect) {
    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "  ╦  ╦╔═╗╦  ╦═╗ ╦",
            Style::default()
                .fg(app.theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "  ╚╗╔╝║╣ ║  ║╔╩╦╝   Vim modal editing, powered by a Helix engine",
            Style::default().fg(app.theme.accent),
        )),
        Line::from(Span::styled(
            "   ╚╝ ╚═╝╩═╝╩╩ ╚═   Rope • Native Multi-Cursor • Tree-sitter • Built-in LSP",
            Style::default().fg(app.theme.muted),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("  <Space>e ", Style::default().fg(app.theme.syn_keyword).add_modifier(Modifier::BOLD)),
            Span::styled("File explorer sidebar    ", Style::default().fg(app.theme.fg)),
            Span::styled("  <C-n>      ", Style::default().fg(app.theme.syn_function).add_modifier(Modifier::BOLD)),
            Span::styled("Add next occurrence cursor", Style::default().fg(app.theme.fg)),
        ]),
        Line::from(vec![
            Span::styled("  <Space>f ", Style::default().fg(app.theme.syn_keyword).add_modifier(Modifier::BOLD)),
            Span::styled("Fuzzy file picker        ", Style::default().fg(app.theme.fg)),
            Span::styled("  <A-j>/<A-k>", Style::default().fg(app.theme.syn_function).add_modifier(Modifier::BOLD)),
            Span::styled(" Add cursor below / above", Style::default().fg(app.theme.fg)),
        ]),
        Line::from(vec![
            Span::styled("  <Space>/ ", Style::default().fg(app.theme.syn_keyword).add_modifier(Modifier::BOLD)),
            Span::styled("Global live grep         ", Style::default().fg(app.theme.fg)),
            Span::styled("  Visual s/S ", Style::default().fg(app.theme.syn_function).add_modifier(Modifier::BOLD)),
            Span::styled("Helix regex select / split", Style::default().fg(app.theme.fg)),
        ]),
        Line::from(vec![
            Span::styled("  <Space>s ", Style::default().fg(app.theme.syn_keyword).add_modifier(Modifier::BOLD)),
            Span::styled("Document symbols (AST)   ", Style::default().fg(app.theme.fg)),
            Span::styled("  daf / cif  ", Style::default().fg(app.theme.syn_function).add_modifier(Modifier::BOLD)),
            Span::styled("Tree-sitter AST text objects", Style::default().fg(app.theme.fg)),
        ]),
        Line::from(vec![
            Span::styled("  <Space>? ", Style::default().fg(app.theme.syn_keyword).add_modifier(Modifier::BOLD)),
            Span::styled("Full keybinding reference", Style::default().fg(app.theme.fg)),
            Span::styled("  :theme     ", Style::default().fg(app.theme.syn_function).add_modifier(Modifier::BOLD)),
            Span::styled("monochrome (default) | catppuccin | tokyonight | gruvbox | helix", Style::default().fg(app.theme.fg)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "  Press `i` to start typing, `<Space>e` for file explorer, `<Space>f` for fuzzy finder, or `:q` to quit.",
            Style::default().fg(app.theme.muted),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(app.theme.bg)),
        area,
    );
}

fn render_statusline(frame: &mut Frame, app: &App, area: Rect) {
    if app.explorer_open && app.explorer_focused {
        if let Some(ex) = &app.explorer {
            let selected_rel = ex
                .selected_entry()
                .map(|e| ex.relative_display(&e.path))
                .unwrap_or_else(|| ex.root_dir.display().to_string());
            let mut left_spans = vec![
                Span::styled(" EXPLORER ", app.theme.mode_style(Mode::Command)),
                Span::styled(
                    format!(" {selected_rel} "),
                    Style::default()
                        .fg(app.theme.status_fg)
                        .bg(app.theme.status_bg)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            let pos_str = if ex.entries.is_empty() {
                "0/0".to_string()
            } else {
                format!("{}/{}", ex.selected + 1, ex.entries.len())
            };
            let right_text =
                format!("a:new r:ren d:del /:filter H:hidden q:close │ {pos_str}");
            let left_len: usize = left_spans.iter().map(|s| s.content.chars().count()).sum();
            let right_len = right_text.chars().count() + 1;
            let pad = (area.width as usize).saturating_sub(left_len + right_len);
            left_spans.push(Span::styled(
                " ".repeat(pad),
                Style::default().bg(app.theme.status_bg),
            ));
            left_spans.push(Span::styled(
                format!("{right_text} "),
                Style::default()
                    .fg(app.theme.status_fg)
                    .bg(app.theme.status_bg),
            ));
            frame.render_widget(Paragraph::new(Line::from(left_spans)), area);
            return;
        }
    }

    let doc = app.active_doc();
    let slice = doc.text.slice(..);
    let (pos, line) = primary_cursor_pos_and_line(doc, app.vim.mode);
    let total_lines = movement::effective_line_count(slice).max(line + 1).max(1);
    let col = pos.saturating_sub(doc.text.line_to_char(line));
    let pct = ((line + 1) * 100) / total_lines;
    let (errs, warns) = doc.diagnostic_counts();
    let sel_count = doc.selection.len();
    let pending = app.vim.pending_display();

    let mut left_spans = vec![
        Span::styled(
            format!(" {} ", app.vim.mode.label()),
            app.theme.mode_style(app.vim.mode),
        ),
        Span::styled(
            format!(
                " {}{} ",
                doc.display_name(),
                if doc.is_modified() { " [+]" } else { "" }
            ),
            Style::default()
                .fg(app.theme.status_fg)
                .bg(app.theme.status_bg)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    if sel_count > 1 {
        left_spans.push(Span::styled(
            format!(" {sel_count} cursors "),
            Style::default()
                .bg(app.theme.secondary_cursor_bg)
                .fg(app.theme.secondary_cursor_fg)
                .add_modifier(Modifier::BOLD),
        ));
    }

    if let Some(reg) = app.vim.recording_register() {
        left_spans.push(Span::styled(
            format!(" recording @{reg} "),
            Style::default()
                .fg(app.theme.accent)
                .bg(app.theme.status_bg)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let disk_label = match doc.disk_status() {
        DiskStatus::Unchanged => None,
        DiskStatus::Changed => Some(" [disk changed] "),
        DiskStatus::Deleted => Some(" [deleted] "),
    };
    if let Some(label) = disk_label {
        left_spans.push(Span::styled(
            label,
            Style::default()
                .fg(app.theme.accent)
                .bg(app.theme.status_bg)
                .add_modifier(Modifier::BOLD),
        ));
    }

    left_spans.push(Span::styled(
        format!(" [{}] ", doc.language.name()),
        Style::default()
            .fg(app.theme.muted)
            .bg(app.theme.status_bg),
    ));

    let lsp_label = app.lsp.status_label(doc.language);
    let right_text = format!(
        "{}E:{} W:{} │ {} │ Ln {}, Col {} ({}%)",
        if pending.is_empty() {
            String::new()
        } else {
            format!("[{pending}] │ ")
        },
        errs,
        warns,
        lsp_label,
        line + 1,
        col + 1,
        pct
    );

    let left_len: usize = left_spans.iter().map(|s| s.content.chars().count()).sum();
    let right_len = right_text.chars().count() + 1;
    let pad = (area.width as usize).saturating_sub(left_len + right_len);

    left_spans.push(Span::styled(
        " ".repeat(pad),
        Style::default().bg(app.theme.status_bg),
    ));
    left_spans.push(Span::styled(
        format!("{right_text} "),
        Style::default()
            .fg(app.theme.status_fg)
            .bg(app.theme.status_bg),
    ));

    frame.render_widget(Paragraph::new(Line::from(left_spans)), area);
}

fn render_command_bar(frame: &mut Frame, app: &App, area: Rect) {
    if app.explorer_open && app.explorer_focused {
        if let Some(ex) = &app.explorer {
            if let Some(prompt) = &ex.prompt {
                let (prefix, input, accent_color) = match prompt {
                    ExplorerPrompt::Create { base_dir, input } => {
                        let rel = ex.relative_display(base_dir);
                        let loc = if rel.is_empty() {
                            ex.root_label()
                        } else {
                            format!("{rel}/")
                        };
                        (
                            format!(" New in {loc} (end with / for dir): "),
                            input.as_str(),
                            app.theme.accent,
                        )
                    }
                    ExplorerPrompt::Rename { target, input } => {
                        let old = ex.relative_display(target);
                        (format!(" Rename '{old}' -> "), input.as_str(), app.theme.accent)
                    }
                    ExplorerPrompt::Delete {
                        target,
                        is_dir,
                        input,
                    } => {
                        let kind = if *is_dir { "directory" } else { "file" };
                        let rel = ex.relative_display(target);
                        (
                            format!(" Delete {kind} '{rel}'? (y/N): "),
                            input.as_str(),
                            app.theme.diag_error,
                        )
                    }
                    ExplorerPrompt::Filter { input } => {
                        (" Filter explorer: ".to_string(), input.as_str(), app.theme.accent)
                    }
                };
                let content = Line::from(vec![
                    Span::styled(
                        prefix,
                        Style::default()
                            .fg(accent_color)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(input.to_string(), Style::default().fg(app.theme.fg)),
                    Span::styled("█", Style::default().fg(accent_color)),
                ]);
                frame.render_widget(
                    Paragraph::new(content).style(Style::default().bg(app.theme.surface)),
                    area,
                );
                return;
            }
            if ex.pending_ctrl_w {
                let focus_hint = match app.options.explorer_position {
                    ExplorerPosition::Left => "l/w",
                    ExplorerPosition::Right => "h/w",
                };
                let content = Line::from(Span::styled(
                    format!(" <C-w> ({focus_hint}: focus editor, q: close explorer)"),
                    Style::default()
                        .fg(app.theme.accent)
                        .add_modifier(Modifier::BOLD),
                ));
                frame.render_widget(
                    Paragraph::new(content).style(Style::default().bg(app.theme.surface)),
                    area,
                );
                return;
            }
        }
    }

    let content = match app.vim.mode {
        Mode::Command => Line::from(vec![
            Span::styled(":", Style::default().fg(app.theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(app.vim.prompt_buffer.clone(), Style::default().fg(app.theme.fg)),
            Span::styled("█", Style::default().fg(app.theme.accent)),
        ]),
        Mode::Search { forward } => Line::from(vec![
            Span::styled(
                if forward { "/" } else { "?" },
                Style::default().fg(app.theme.accent).add_modifier(Modifier::BOLD),
            ),
            Span::styled(app.vim.prompt_buffer.clone(), Style::default().fg(app.theme.fg)),
            Span::styled("█", Style::default().fg(app.theme.accent)),
        ]),
        Mode::MultiCursorRegex { split } => Line::from(vec![
            Span::styled(
                if split { "split regex: " } else { "select regex: " },
                Style::default()
                    .fg(app.theme.secondary_cursor_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(app.vim.prompt_buffer.clone(), Style::default().fg(app.theme.fg)),
            Span::styled("█", Style::default().fg(app.theme.secondary_cursor_bg)),
        ]),
        _ => Line::from(Span::styled(
            format!(" {}", app.status_message),
            Style::default().fg(app.theme.muted),
        )),
    };

    frame.render_widget(
        Paragraph::new(content).style(Style::default().bg(app.theme.surface)),
        area,
    );
}

fn render_which_key(
    frame: &mut Frame,
    app: &App,
    editor_area: Rect,
    title: &str,
    hints: &[(&str, &str)],
) {
    let height = (hints.len() as u16 + 2).min(editor_area.height);
    let width = 46u16.min(editor_area.width);
    let rect = Rect {
        x: editor_area.x + editor_area.width.saturating_sub(width + 1),
        y: editor_area.y + editor_area.height.saturating_sub(height + 1),
        width,
        height,
    };

    frame.render_widget(Clear, rect);
    let lines: Vec<Line<'static>> = hints
        .iter()
        .map(|(k, desc)| {
            Line::from(vec![
                Span::styled(
                    format!(" {:<10} ", k),
                    Style::default()
                        .fg(app.theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled((*desc).to_string(), Style::default().fg(app.theme.fg)),
            ])
        })
        .collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {title} "))
        .border_style(Style::default().fg(app.theme.accent))
        .style(Style::default().bg(app.theme.surface));
    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

fn render_hover_popup(frame: &mut Frame, app: &App, area: Rect, text: &str) {
    let w = (area.width * 60 / 100).max(30).min(area.width);
    let h = (text.lines().count() as u16 + 3).clamp(5, area.height / 2);
    let rect = Rect {
        x: area.x + (area.width.saturating_sub(w)) / 2,
        y: area.y + 1,
        width: w,
        height: h,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" LSP Hover (Esc to close) ")
        .border_style(Style::default().fg(app.theme.accent))
        .style(Style::default().bg(app.theme.surface).fg(app.theme.fg));
    frame.render_widget(
        Paragraph::new(text.to_string())
            .wrap(Wrap { trim: false })
            .block(block),
        rect,
    );
}

fn render_completion_popup(frame: &mut Frame, app: &App, area: Rect) {
    let Some(pop) = &app.completion_popup else {
        return;
    };
    let h = (pop.items.len() as u16 + 2).min(12).min(area.height);
    let w = 44u16.min(area.width);
    let rect = Rect {
        x: area.x + 6.min(area.width.saturating_sub(w)),
        y: area.y + area.height.saturating_sub(h + 2),
        width: w,
        height: h,
    };
    frame.render_widget(Clear, rect);
    let items: Vec<ListItem> = pop
        .items
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let style = if i == pop.selected {
                Style::default()
                    .bg(app.theme.selection_bg)
                    .fg(app.theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.fg)
            };
            let label = match &c.detail {
                Some(d) => format!("{}  {}", c.label, d),
                None => c.label.clone(),
            };
            ListItem::new(label).style(style)
        })
        .collect();
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Completions (Tab/Enter) ")
        .border_style(Style::default().fg(app.theme.accent))
        .style(Style::default().bg(app.theme.surface));
    frame.render_widget(List::new(items).block(block), rect);
}

fn render_picker_modal(frame: &mut Frame, app: &App, area: Rect) {
    let Some(picker) = &app.picker else {
        return;
    };
    let modal = centered_rect(86, 82, area);
    frame.render_widget(Clear, modal);

    let outer = Block::default()
        .borders(Borders::ALL)
        .title(format!(
            " {} ({}/{}) ",
            picker.kind.title(),
            picker.filtered_indices.len(),
            picker.all_items.len()
        ))
        .border_style(Style::default().fg(app.theme.accent))
        .style(Style::default().bg(app.theme.surface));
    let inner = outer.inner(modal);
    frame.render_widget(outer, modal);

    let cols = Layout::default()
        .direction(LayoutDir::Horizontal)
        .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
        .split(inner);

    let left_rows = Layout::default()
        .direction(LayoutDir::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(1)])
        .split(cols[0]);

    // Query input box
    let query_box = Paragraph::new(Line::from(vec![
        Span::styled("> ", Style::default().fg(app.theme.accent).add_modifier(Modifier::BOLD)),
        Span::styled(picker.query.clone(), Style::default().fg(app.theme.fg)),
        Span::styled("█", Style::default().fg(app.theme.accent)),
    ]))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Query ")
            .border_style(Style::default().fg(app.theme.border)),
    );
    frame.render_widget(query_box, left_rows[0]);

    // Filtered list
    let visible_h = left_rows[1].height.saturating_sub(2) as usize;
    let scroll_start = if picker.selected >= visible_h && visible_h > 0 {
        picker.selected + 1 - visible_h
    } else {
        0
    };
    let list_items: Vec<ListItem> = picker
        .filtered_indices
        .iter()
        .enumerate()
        .skip(scroll_start)
        .take(visible_h.max(1))
        .map(|(vis_idx, &item_idx)| {
            let item = &picker.all_items[item_idx];
            let selected = vis_idx == picker.selected;
            let style = if selected {
                Style::default()
                    .bg(app.theme.selection_bg)
                    .fg(app.theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.fg)
            };
            let text = match &item.detail {
                Some(d) => format!("{}  ({})", item.label, d),
                None => item.label.clone(),
            };
            ListItem::new(text).style(style)
        })
        .collect();
    frame.render_widget(
        List::new(list_items).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(app.theme.border)),
        ),
        left_rows[1],
    );

    // Live preview pane
    let preview_lines: Vec<Line<'static>> = match &picker.preview_cache {
        Some((_, lines)) => lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                Line::from(vec![
                    Span::styled(
                        format!("{:>3} ", i + 1),
                        Style::default().fg(app.theme.gutter_fg),
                    ),
                    Span::styled(l.clone(), Style::default().fg(app.theme.fg)),
                ])
            })
            .collect(),
        None => vec![Line::from(Span::styled(
            "  No preview available",
            Style::default().fg(app.theme.muted),
        ))],
    };
    frame.render_widget(
        Paragraph::new(preview_lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Preview ")
                .border_style(Style::default().fg(app.theme.border)),
        ),
        cols[1],
    );
}

fn render_help_modal(frame: &mut Frame, app: &App, area: Rect) {
    let modal = centered_rect(76, 78, area);
    frame.render_widget(Clear, modal);
    let help_lines = vec![
        Line::from(Span::styled(
            "Velix — Vim Grammar + Helix Core Engine",
            Style::default()
                .fg(app.theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled("Vim Verb -> Motion / Text Objects:", Style::default().fg(app.theme.syn_keyword).add_modifier(Modifier::BOLD))),
        Line::from("  d/c/y/>/< + motion     Delete, Change, Yank, Indent, Dedent (e.g. 3dw, ci\", dap)"),
        Line::from("  dd / cc / yy / D / C   Linewise & EOL shorthands; `.` dot-repeat; `u` / `<C-r>` undo tree"),
        Line::from("  v / V / <C-v>          Visual, Visual-Line, Visual-Block (multi-cursor block I/A)"),
        Line::from("  J / gJ                 Join selected lines (or 3J) with a space / as they are"),
        Line::from("  \"a..\"z / m<x> / '<x>   Multi-cursor registers & ChangeSet-tracked marks"),
        Line::from("  y / p (\"+y / \"+p)      System clipboard synced by default (:set clipboard= to disable)"),
        Line::from("  qa..q / @a / @@        Record / play / replay a macro (3@a; Ctrl-C interrupts)"),
        Line::from(""),
        Line::from(Span::styled("Helix Native Multi-Cursor & Tree-sitter Superpowers:", Style::default().fg(app.theme.syn_function).add_modifier(Modifier::BOLD))),
        Line::from("  <C-n>                  Add next occurrence of word/selection as a cursor"),
        Line::from("  <A-j> / <A-k>          Add cursor below / above"),
        Line::from("  Visual `s` / `S`       Select / split regex matches inside selection into multi-cursors"),
        Line::from("  ( / ) / <A-,>          Rotate primary cursor / collapse back to single cursor"),
        Line::from("  <A-o> / <A-i>          Tree-sitter AST expand / shrink selection"),
        Line::from("  if/af ic/ac ia/aa im   Tree-sitter AST objects (function, class, arg, comment)"),
        Line::from("  ]f / [f, ]c / [c       Jump to next / previous function or class"),
        Line::from(""),
        Line::from(Span::styled("Batteries-Included Leader (<Space>) & Ex Commands:", Style::default().fg(app.theme.syn_string).add_modifier(Modifier::BOLD))),
        Line::from("  <Space>e / E / :Ex     Toggle File Explorer / Focus & reveal active file"),
        Line::from("  <Space>f / b / /       Fuzzy File Picker / Buffers / Global Live Grep"),
        Line::from("  <Space>s / d / k       Document Symbols / LSP Diagnostics / LSP Hover (`K`)"),
        Line::from("  gd / gr / ]d / [d      LSP Go to Definition / References / Next-Prev Diagnostic"),
        Line::from("  <C-w>v / s / h,j,k,l   Vertical/Horizontal splits & navigation (incl. explorer)"),
        Line::from("  :w! / :e!              File changed on disk: overwrite it / load it"),
        Line::from("  :w :wa :q :qa :wq :wqa :e :%s/a/b/g  (:wall, :qall, :wqall, :xa, ! to force)"),
        Line::from("  :update / :checkupdate Check or install latest Velix release (:update! to reinstall)"),
        Line::from("  :theme monochrome|catppuccin|tokyonight|gruvbox|helix"),
        Line::from(""),
        Line::from(Span::styled("File Explorer Keys (when sidebar is focused):", Style::default().fg(app.theme.syn_type).add_modifier(Modifier::BOLD))),
        Line::from("  j/k gg/G h/l Enter     Navigate, collapse/parent, expand/open file (p: preview, v/s: split)"),
        Line::from("  a / r / d / y,Y        New file (end / for dir) / Rename / Delete / Copy rel or abs path"),
        Line::from("  / / H(.) / R / - / C   Filter / Hidden files / Refresh / Parent dir / Set root (< > resize)"),
        Line::from("  Esc / <C-w>l / q       Clear filter or focus editor / Close explorer"),
        Line::from(""),
        Line::from(Span::styled("Press Esc, q, or Enter to close.", Style::default().fg(app.theme.muted))),
    ];
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Velix Help ")
        .border_style(Style::default().fg(app.theme.accent))
        .style(Style::default().bg(app.theme.surface).fg(app.theme.fg));
    frame.render_widget(
        Paragraph::new(help_lines)
            .wrap(Wrap { trim: false })
            .block(block),
        modal,
    );
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(LayoutDir::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(LayoutDir::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vert[1])[1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode as CtKeyCode, KeyEvent as CtKeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;
    use ratatui::Terminal;
    use tokio::sync::mpsc;

    #[test]
    fn default_theme_is_monochrome_with_mode_cursors() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let root = std::env::current_dir().unwrap();
        let app = App::new(root, &[], tx).unwrap();
        assert_eq!(app.theme.name, "monochrome");
        assert_eq!(app.theme.bg, Color::Rgb(249, 249, 249));
        assert_eq!(
            app.theme.primary_cursor_style(Mode::Normal).bg,
            Some(Color::Rgb(217, 162, 27))
        );
        assert_eq!(
            app.theme.primary_cursor_style(Mode::Insert).bg,
            Some(Color::Rgb(232, 102, 28))
        );
        assert_eq!(
            app.theme.primary_cursor_style(Mode::Visual).bg,
            Some(Color::Rgb(74, 134, 212))
        );
    }

    #[test]
    fn renders_editor_multicursor_and_which_key_without_panic() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let root = std::env::current_dir().unwrap();
        let sample = root.join("velix-core/src/selection.rs");
        let files = if sample.exists() { vec![sample] } else { vec![] };
        let mut app = App::new(root, &files, tx).unwrap();

        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();

        // Initial render
        terminal.draw(|f| draw(f, &mut app)).unwrap();

        // Press Space to trigger Which-Key popup and render
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(' '), KeyModifiers::NONE));
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();
        let rendered: String = buf
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect::<Vec<_>>()
            .join("");
        assert!(rendered.contains("Space (Helix Leader)"));
        assert!(rendered.contains("NORMAL"));

        // Press `f` to open fuzzy file picker and render
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('f'), KeyModifiers::NONE));
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect::<Vec<_>>()
            .join("");
        assert!(rendered.contains("File Picker"));
    }

    #[test]
    fn renders_file_explorer_sidebar_and_prompts_without_panic() {
        let dir = std::env::temp_dir().join(format!("velix-ui-explorer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        let file = dir.join("hello.txt");
        std::fs::write(&file, "hello world\n").unwrap();

        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(dir.clone(), &[file], tx).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();

        // Open explorer with <Space>e
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(' '), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('e'), KeyModifiers::NONE));
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect::<Vec<_>>()
            .join("");
        assert!(rendered.contains("EXPLORER"));
        assert!(rendered.contains("docs/"));
        assert!(rendered.contains("hello.txt"));

        // Trigger filter prompt `/`
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('/'), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('h'), KeyModifiers::NONE));
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect::<Vec<_>>()
            .join("");
        assert!(rendered.contains("Filter explorer:"));

        // Switch explorer position to Right and verify entries render in the right half
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Esc, KeyModifiers::NONE));
        app.options.explorer_position = ExplorerPosition::Right;
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();
        let mut right_half = String::new();
        for y in 0..28 {
            for x in 68..100 {
                right_half.push_str(buf[(x, y)].symbol());
            }
        }
        assert!(right_half.contains("docs/"));
        assert!(right_half.contains("hello.txt"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_line_below_without_trailing_newline_renders_visible_insert_cursor() {
        let dir = std::env::temp_dir().join(format!("velix-ui-open-below-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("no_eof_nl.txt");
        std::fs::write(&file, "hello").unwrap();

        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(dir.clone(), &[file], tx).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();

        // Press `o` to open a new trailing line and enter Insert mode
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('o'), KeyModifiers::NONE));
        assert_eq!(app.vim.mode, Mode::Insert);
        terminal.draw(|f| draw(f, &mut app)).unwrap();

        // Gutter width for <= 999 lines with line numbers enabled is 3 digits + 3 = 6
        let cursor_x = 6u16;
        let cursor_y = 1u16;
        let buf = terminal.backend().buffer();

        // Line 2 must be rendered (not `~`), with the Insert cursor block and full-row cursorline bg
        let row1_gutter: String = (0..cursor_x).map(|x| buf[(x, cursor_y)].symbol()).collect();
        assert!(row1_gutter.contains('2'), "expected line number 2, got {row1_gutter:?}");
        assert!(!row1_gutter.contains('~'));
        assert_eq!(
            buf[(cursor_x, cursor_y)].bg,
            app.theme.primary_cursor_style(Mode::Insert).bg.unwrap()
        );
        assert_eq!(buf[(cursor_x + 1, cursor_y)].bg, app.theme.cursor_line_bg);
        assert_eq!(buf[(79, cursor_y)].bg, app.theme.cursor_line_bg);

        // Statusline reports Ln 2, Col 1
        let status_row: String = (0..80).map(|x| buf[(x, 10)].symbol()).collect();
        assert!(status_row.contains("INSERT"));
        assert!(status_row.contains("Ln 2, Col 1"));

        // Native hardware cursor is positioned on the exact Insert cursor cell
        let hw_pos = terminal.get_cursor_position().unwrap();
        assert_eq!((hw_pos.x, hw_pos.y), (cursor_x, cursor_y));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_line_above_on_indented_line_and_empty_buffer_show_insert_cursor() {
        let dir = std::env::temp_dir().join(format!("velix-ui-open-above-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("indented.rs");
        std::fs::write(&file, "    let x = 1;\n").unwrap();

        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(dir.clone(), &[file], tx).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();

        // Press `O` to open an indented line above and enter Insert mode
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('O'), KeyModifiers::SHIFT));
        assert_eq!(app.vim.mode, Mode::Insert);
        terminal.draw(|f| draw(f, &mut app)).unwrap();

        let cursor_x = 6u16 + 4; // gutter (6) + 4 spaces of auto-indent
        let cursor_y = 0u16;
        let buf = terminal.backend().buffer();
        assert_eq!(
            buf[(cursor_x, cursor_y)].bg,
            app.theme.primary_cursor_style(Mode::Insert).bg.unwrap()
        );
        assert_eq!(buf[(cursor_x + 1, cursor_y)].bg, app.theme.cursor_line_bg);
        let status_row: String = (0..80).map(|x| buf[(x, 10)].symbol()).collect();
        assert!(status_row.contains("Ln 1, Col 5"));
        let hw_pos = terminal.get_cursor_position().unwrap();
        assert_eq!((hw_pos.x, hw_pos.y), (cursor_x, cursor_y));

        // Also test `o` on an empty scratch buffer (leaving welcome screen cleanly)
        let (tx2, _rx2) = mpsc::unbounded_channel();
        let mut empty_app = App::new(dir.clone(), &[], tx2).unwrap();
        let mut empty_term = Terminal::new(TestBackend::new(80, 12)).unwrap();
        empty_app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('o'), KeyModifiers::NONE));
        empty_term.draw(|f| draw(f, &mut empty_app)).unwrap();
        let empty_buf = empty_term.backend().buffer();
        assert_eq!(
            empty_buf[(6, 1)].bg,
            empty_app.theme.primary_cursor_style(Mode::Insert).bg.unwrap()
        );
        let empty_hw = empty_term.get_cursor_position().unwrap();
        assert_eq!((empty_hw.x, empty_hw.y), (6, 1));

        // Every built-in theme defines a distinct Insert cursor color
        for name in ["monochrome", "catppuccin", "tokyonight", "gruvbox", "helix"] {
            let theme = crate::theme::Theme::by_name(name).unwrap();
            assert!(
                theme.primary_cursor_insert_bg.is_some(),
                "theme {name} should define primary_cursor_insert_bg"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_line_below_at_bottom_of_long_file_scrolls_and_shows_cursor() {
        let dir = std::env::temp_dir().join(format!("velix-ui-open-scroll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("long.txt");
        let content = (1..=20)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n"); // no trailing newline
        std::fs::write(&file, content).unwrap();

        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(dir.clone(), &[file], tx).unwrap();
        // Height 8 => editor pane has 6 rows (y = 0..6), status at y = 6, cmd at y = 7
        let mut terminal = Terminal::new(TestBackend::new(80, 8)).unwrap();

        // Jump to last line with `G`, then open new trailing line with `o`
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('G'), KeyModifiers::SHIFT));
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('o'), KeyModifiers::NONE));
        terminal.draw(|f| draw(f, &mut app)).unwrap();

        let hw_pos = terminal.get_cursor_position().unwrap();
        assert_eq!(hw_pos.x, 6);
        assert!(hw_pos.y < 6, "cursor row {} must be inside editor viewport", hw_pos.y);

        let buf = terminal.backend().buffer();
        let cursor_row = hw_pos.y;
        let row_gutter: String = (0..6).map(|x| buf[(x, cursor_row)].symbol()).collect();
        assert!(
            row_gutter.contains("21"),
            "expected line 21 on cursor row {cursor_row}, got {row_gutter:?}"
        );
        assert_eq!(
            buf[(6, cursor_row)].bg,
            app.theme.primary_cursor_style(Mode::Insert).bg.unwrap()
        );
        assert_eq!(buf[(7, cursor_row)].bg, app.theme.cursor_line_bg);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Drive the whole app (pickers, splits, scrolling) with pseudo-random keys and render
    /// every frame at several terminal sizes, including unusably small ones.
    #[test]
    fn random_keys_render_without_panic() {
        const KEYS: &str = "hjklwbeG$0dcyxpPvVuoOiaIAJ.nN*/() 'gzfbds?qrt]c[\"3";
        let root = std::env::temp_dir().join(format!("velix-ui-fuzz-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("sample.txt");
        let text = "한글 wide 🎉 chars\n\tTabbed line\n\n".repeat(30) + &"long ".repeat(80);
        std::fs::write(&file, text).unwrap();

        let chars: Vec<char> = KEYS.chars().collect();
        let rounds: u64 = std::env::var("VELIX_FUZZ_ROUNDS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(40);
        for seed in 0..rounds {
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut next = |bound: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state % bound as u64) as usize
            };
            let (tx, _rx) = mpsc::unbounded_channel();
            let mut app = App::new(root.clone(), &[file.clone()], tx).unwrap();
            let (w, h) = [(100, 30), (40, 10), (8, 3), (1, 1)][next(4)];
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            for _ in 0..60 {
                let (code, mods) = match next(8) {
                    0 => (CtKeyCode::Esc, KeyModifiers::NONE),
                    1 => (CtKeyCode::Enter, KeyModifiers::NONE),
                    2 => (
                        CtKeyCode::Char(['w', 'd', 'u', 'f', 'b', 'n', 'v', 'r'][next(8)]),
                        KeyModifiers::CONTROL,
                    ),
                    3 => (CtKeyCode::Char(['j', 'k', 'o'][next(3)]), KeyModifiers::ALT),
                    _ => (CtKeyCode::Char(chars[next(chars.len())]), KeyModifiers::NONE),
                };
                app.handle_crossterm_key(CtKeyEvent::new(code, mods));
                terminal.draw(|f| draw(f, &mut app)).unwrap();
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
