use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Cell, Clear, List, ListItem, Paragraph, Row, Table, Wrap},
    Frame,
};

use crate::app::App;
use crate::fs_utils::{format_size, get_git_branch};
use crate::types::{
    AppMode, ColorHint, MessageType, PreviewContent, PromptAction,
};

// Color Palette
const COLOR_ACCENT: Color = Color::Cyan;
const COLOR_BLUE: Color = Color::Rgb(100, 149, 237); // Cornflower Blue (PowerShell feel)
const COLOR_GREEN: Color = Color::Rgb(80, 200, 120);
const COLOR_YELLOW: Color = Color::Rgb(240, 190, 70);
const COLOR_RED: Color = Color::Rgb(255, 99, 71);
const COLOR_PURPLE: Color = Color::Rgb(180, 120, 240);
const COLOR_MUTED: Color = Color::Rgb(120, 130, 145);
const COLOR_HIGHLIGHT_BG: Color = Color::Rgb(40, 50, 75);
const COLOR_MARKED: Color = Color::Rgb(255, 140, 0);

pub fn draw(f: &mut Frame, app: &App) {
    let size = f.area();

    // Main layout: Header (1), Content/Columns (rest), Status bar (1), Command/Toast (1)
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Top header / breadcrumbs
            Constraint::Min(3),    // Miller columns
            Constraint::Length(1), // Status bar
            Constraint::Length(1), // Command / toast bar
        ])
        .split(size);

    draw_header(f, app, chunks[0]);
    draw_miller_columns(f, app, chunks[1]);
    draw_status_bar(f, app, chunks[2]);
    draw_command_bar(f, app, chunks[3]);

    // Draw Popups / Modals if active
    match &app.mode {
        AppMode::DrivePicker => draw_drive_picker(f, app),
        AppMode::Help => draw_help_modal(f),
        AppMode::Confirm { title, message, .. } => draw_confirm_modal(f, title, message),
        AppMode::InputPrompt { title, value, cursor_pos, action } => {
            draw_input_modal(f, title, value, *cursor_pos, action)
        }
        AppMode::MessageModal { title, lines, scroll } => {
            draw_message_modal(f, title, lines, *scroll)
        }
        AppMode::ContextMenu { selected_index, x, y } => {
            draw_context_menu(f, app, *selected_index, *x, *y)
        }
        _ => {}
    }
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let git_info = get_git_branch(&app.current_dir);
    let git_span = if let Some(branch) = git_info {
        vec![
            Span::styled("  ", Style::default()),
            Span::styled(" ", Style::default().fg(COLOR_GREEN).add_modifier(Modifier::BOLD)),
            Span::styled(branch, Style::default().fg(COLOR_GREEN)),
        ]
    } else {
        vec![]
    };

    let path_str = app.current_dir.to_string_lossy();
    let mut header_spans = vec![
        Span::styled(" 󰉋 ", Style::default().fg(COLOR_BLUE).add_modifier(Modifier::BOLD)),
        Span::styled("PowerRanger", Style::default().fg(COLOR_ACCENT).add_modifier(Modifier::BOLD)),
        Span::styled(" │ ", Style::default().fg(COLOR_MUTED)),
        Span::styled(path_str.to_string(), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
    ];
    header_spans.extend(git_span);

    if !app.filter_query.is_empty() {
        header_spans.extend(vec![
            Span::styled("  [Filter: ", Style::default().fg(COLOR_YELLOW)),
            Span::styled(&app.filter_query, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
            Span::styled("]", Style::default().fg(COLOR_YELLOW)),
        ]);
    }

    let header = Paragraph::new(Line::from(header_spans))
        .style(Style::default().bg(COLOR_HIGHLIGHT_BG));
    f.render_widget(header, area);
}

fn draw_miller_columns(f: &mut Frame, app: &App, area: Rect) {
    // 3 Columns: Parent (20%), Current (35%), Preview (45%)
    let col_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(20),
            Constraint::Percentage(35),
            Constraint::Percentage(45),
        ])
        .split(area);

    draw_parent_column(f, app, col_chunks[0]);
    draw_current_column(f, app, col_chunks[1]);
    draw_preview_column(f, app, col_chunks[2]);
}

fn draw_parent_column(f: &mut Frame, app: &App, area: Rect) {
    let title = if let Some(parent) = &app.parent_dir {
        parent.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| parent.to_string_lossy().to_string())
    } else {
        "Parent".to_string()
    };

    let items: Vec<ListItem> = app
        .parent_entries
        .iter()
        .enumerate()
        .map(|(idx, entry)| {
            let is_selected = idx == app.parent_selected_index;
            let icon = entry.icon;
            let name = &entry.name;

            let line = Line::from(vec![
                Span::styled(format!("{} ", icon), Style::default().fg(COLOR_MUTED)),
                Span::styled(name.to_string(), if is_selected {
                    Style::default().fg(COLOR_ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(COLOR_MUTED)
                }),
            ]);

            let style = if is_selected {
                Style::default().bg(COLOR_HIGHLIGHT_BG)
            } else {
                Style::default()
            };

            ListItem::new(line).style(style)
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" {} ", title))
                .title_style(Style::default().fg(COLOR_MUTED))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(COLOR_MUTED)),
        );

    f.render_widget(list, area);
}

fn draw_current_column(f: &mut Frame, app: &App, area: Rect) {
    let cur_name = app
        .current_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| app.current_dir.to_string_lossy().to_string());

    let filtered = app.filtered_entries();
    let total_count = filtered.len();

    // Calculate visible window
    let visible_height = area.height.saturating_sub(2) as usize;
    let scroll_offset = if total_count <= visible_height {
        0
    } else if app.selected_index >= visible_height {
        app.selected_index.saturating_sub(visible_height / 2)
    } else {
        0
    };

    let items: Vec<ListItem> = filtered
        .iter()
        .enumerate()
        .skip(scroll_offset)
        .take(visible_height)
        .map(|(idx, entry)| {
            let is_selected = idx == app.selected_index;
            let is_marked = app.marked_files.contains(&entry.path);

            let mark_span = if is_marked {
                Span::styled(" ✔ ", Style::default().fg(COLOR_MARKED).add_modifier(Modifier::BOLD))
            } else if is_selected {
                Span::styled(" ▸ ", Style::default().fg(COLOR_ACCENT).add_modifier(Modifier::BOLD))
            } else {
                Span::styled("   ", Style::default())
            };

            let color = match entry.color_hint {
                ColorHint::Directory => COLOR_BLUE,
                ColorHint::Code => COLOR_GREEN,
                ColorHint::Executable => COLOR_RED,
                ColorHint::Archive => COLOR_YELLOW,
                ColorHint::Document => Color::White,
                ColorHint::Media => COLOR_PURPLE,
                ColorHint::Default => Color::Gray,
            };

            let name_style = if is_selected {
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
            } else if entry.is_hidden {
                Style::default().fg(COLOR_MUTED)
            } else {
                Style::default().fg(color)
            };

            let size_str = if entry.is_dir {
                String::new()
            } else {
                format_size(entry.size)
            };

            let symlink_str = if entry.is_symlink { " 🔗" } else { "" };

            let line = Line::from(vec![
                mark_span,
                Span::styled(format!("{} ", entry.icon), Style::default().fg(color)),
                Span::styled(entry.name.clone(), name_style),
                Span::styled(symlink_str, Style::default().fg(COLOR_YELLOW)),
                Span::styled(
                    if size_str.is_empty() { String::new() } else { format!("  {}", size_str) },
                    Style::default().fg(COLOR_MUTED),
                ),
            ]);

            let item_style = if is_selected {
                Style::default().bg(COLOR_HIGHLIGHT_BG)
            } else {
                Style::default()
            };

            ListItem::new(line).style(item_style)
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" {} ({}) ", cur_name, total_count))
                .title_style(Style::default().fg(COLOR_ACCENT).add_modifier(Modifier::BOLD))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(COLOR_ACCENT)),
        );

    f.render_widget(list, area);
}

fn draw_preview_column(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(" Preview ")
        .title_style(Style::default().fg(COLOR_BLUE).add_modifier(Modifier::BOLD))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(COLOR_MUTED));

    let inner = block.inner(area);
    f.render_widget(block, area);

    match &app.preview {
        PreviewContent::Directory { items, total_count } => {
            let mut list_items = Vec::new();
            list_items.push(ListItem::new(Line::from(vec![
                Span::styled(
                    format!("📁 Directory contents ({} items):", total_count),
                    Style::default().fg(COLOR_BLUE).add_modifier(Modifier::BOLD),
                ),
            ])));
            list_items.push(ListItem::new(Line::from("")));

            for (name, icon, is_dir) in items.iter().take(inner.height.saturating_sub(3) as usize) {
                let color = if *is_dir { COLOR_BLUE } else { Color::White };
                list_items.push(ListItem::new(Line::from(vec![
                    Span::styled(format!("  {} ", icon), Style::default().fg(color)),
                    Span::styled(name.clone(), Style::default().fg(color)),
                ])));
            }

            if *total_count > items.len() {
                list_items.push(ListItem::new(Line::from(vec![
                    Span::styled(format!("  ... and {} more items", total_count - items.len()), Style::default().fg(COLOR_MUTED)),
                ])));
            }

            let list = List::new(list_items);
            f.render_widget(list, inner);
        }

        PreviewContent::Text {
            lines,
            total_lines,
            detected_lang,
        } => {
            let visible_lines = inner.height as usize;
            let display_lines: Vec<Line> = lines
                .iter()
                .take(visible_lines)
                .enumerate()
                .map(|(idx, line)| {
                    let line_no = format!("{:4} │ ", idx + 1);
                    Line::from(vec![
                        Span::styled(line_no, Style::default().fg(COLOR_MUTED)),
                        Span::styled(line.to_string(), Style::default().fg(Color::White)),
                    ])
                })
                .collect();

            let paragraph = Paragraph::new(display_lines).block(
                Block::default().title(format!(" [{}] {} lines ", detected_lang, total_lines)),
            );
            f.render_widget(paragraph, inner);
        }

        PreviewContent::Hex { lines, size } => {
            let visible_lines = inner.height as usize;
            let display_lines: Vec<Line> = lines
                .iter()
                .take(visible_lines)
                .map(|line| Line::from(Span::styled(line.clone(), Style::default().fg(COLOR_YELLOW))))
                .collect();

            let paragraph = Paragraph::new(display_lines)
                .block(Block::default().title(format!(" Binary Hex Dump ({}) ", format_size(*size))));
            f.render_widget(paragraph, inner);
        }

        PreviewContent::Zip { items, total_count } => {
            let mut list_items = Vec::new();
            list_items.push(ListItem::new(Line::from(vec![
                Span::styled(
                    format!("📦 Zip Archive ({} entries):", total_count),
                    Style::default().fg(COLOR_YELLOW).add_modifier(Modifier::BOLD),
                ),
            ])));
            list_items.push(ListItem::new(Line::from("")));

            for item in items.iter().take(inner.height.saturating_sub(3) as usize) {
                list_items.push(ListItem::new(Line::from(vec![
                    Span::styled(format!("  {}", item), Style::default().fg(Color::White)),
                ])));
            }

            let list = List::new(list_items);
            f.render_widget(list, inner);
        }

        PreviewContent::MediaInfo { title, details } => {
            let mut list_items = Vec::new();
            list_items.push(ListItem::new(Line::from(vec![
                Span::styled("🖼️  ", Style::default().fg(COLOR_PURPLE)),
                Span::styled(title.clone(), Style::default().fg(COLOR_PURPLE).add_modifier(Modifier::BOLD)),
            ])));
            list_items.push(ListItem::new(Line::from("")));

            for (key, val) in details {
                list_items.push(ListItem::new(Line::from(vec![
                    Span::styled(format!("  {:<12} ", key), Style::default().fg(COLOR_MUTED).add_modifier(Modifier::BOLD)),
                    Span::styled(val.clone(), Style::default().fg(Color::White)),
                ])));
            }

            let list = List::new(list_items);
            f.render_widget(list, inner);
        }

        PreviewContent::Empty => {
            let paragraph = Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled("  <No Preview Available>", Style::default().fg(COLOR_MUTED))),
            ]);
            f.render_widget(paragraph, inner);
        }

        PreviewContent::Error(err) => {
            let paragraph = Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(format!("  ⚠️ {}", err), Style::default().fg(COLOR_RED))),
            ]);
            f.render_widget(paragraph, inner);
        }
    }
}

fn draw_status_bar(f: &mut Frame, app: &App, area: Rect) {
    let filtered = app.filtered_entries();
    let total = filtered.len();
    let pos_str = if total > 0 {
        format!("[{}/{}]", app.selected_index + 1, total)
    } else {
        "[0/0]".to_string()
    };

    let mut spans = Vec::new();

    if let Some(entry) = app.selected_entry() {
        let (r, h, s, a) = (entry.is_readonly, entry.is_hidden, false, true);
        let attr_str = format!(
            "[{}{}{}{}]",
            if r { "R" } else { "-" },
            if h { "H" } else { "-" },
            if s { "S" } else { "-" },
            if a { "A" } else { "-" },
        );

        spans.push(Span::styled(format!(" {} ", attr_str), Style::default().fg(COLOR_YELLOW)));

        if !entry.is_dir {
            spans.push(Span::styled(format!(" {} ", format_size(entry.size)), Style::default().fg(Color::White)));
        }

        if let Some(mod_time) = entry.modified {
            spans.push(Span::styled(
                format!(" {} ", mod_time.format("%Y-%m-%d %H:%M")),
                Style::default().fg(COLOR_MUTED),
            ));
        }
    }

    if !app.marked_files.is_empty() {
        spans.push(Span::styled(
            format!(" [Marked: {}] ", app.marked_files.len()),
            Style::default().fg(COLOR_MARKED).add_modifier(Modifier::BOLD),
        ));
    }

    if let Some(ref clip) = app.clipboard {
        let (action_name, count) = match clip {
            crate::types::ClipboardAction::Copy(v) => ("YANK", v.len()),
            crate::types::ClipboardAction::Cut(v) => ("CUT", v.len()),
        };
        spans.push(Span::styled(
            format!(" [CLIP: {} ({} items)] ", action_name, count),
            Style::default().fg(COLOR_GREEN).add_modifier(Modifier::BOLD),
        ));
    }

    // Right-aligned status
    let right_info = format!("Sort: {} {}   {} ", app.sort_by.name(), if app.sort_ascending { "▲" } else { "▼" }, pos_str);
    let right_span = Span::styled(right_info, Style::default().fg(COLOR_ACCENT));

    // Fill spacing
    let left_len: usize = spans.iter().map(|s| s.width()).sum();
    let right_len = right_span.width();
    let spaces = area.width as usize - left_len.min(area.width as usize);
    let pad = if spaces > right_len {
        " ".repeat(spaces - right_len)
    } else {
        " ".to_string()
    };

    spans.push(Span::raw(pad));
    spans.push(right_span);

    let bar = Paragraph::new(Line::from(spans)).style(Style::default().bg(COLOR_HIGHLIGHT_BG));
    f.render_widget(bar, area);
}

fn draw_command_bar(f: &mut Frame, app: &App, area: Rect) {
    let line = match &app.mode {
        AppMode::Filter => Line::from(vec![
            Span::styled(" Filter: ", Style::default().fg(COLOR_YELLOW).add_modifier(Modifier::BOLD)),
            Span::styled(&app.filter_query, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
            Span::styled("▍", Style::default().fg(COLOR_YELLOW)),
        ]),
        AppMode::Normal => {
            if !app.pending_keys.is_empty() {
                Line::from(vec![
                    Span::styled(" Chord: ", Style::default().fg(COLOR_YELLOW)),
                    Span::styled(&app.pending_keys, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                ])
            } else if let Some((ref msg, ref msg_type, _)) = app.status_message {
                let color = match msg_type {
                    MessageType::Info => COLOR_ACCENT,
                    MessageType::Success => COLOR_GREEN,
                    MessageType::Warning => COLOR_YELLOW,
                    MessageType::Error => COLOR_RED,
                };
                Line::from(vec![
                    Span::styled(" ● ", Style::default().fg(color)),
                    Span::styled(msg.clone(), Style::default().fg(Color::White)),
                ])
            } else {
                Line::from(vec![
                    Span::styled(" [?] Help  [d] Drives  [S] PowerShell  [o] Sort  [q] Quit", Style::default().fg(COLOR_MUTED)),
                ])
            }
        }
        _ => Line::from(""),
    };

    let bar = Paragraph::new(line);
    f.render_widget(bar, area);
}

// Dialogs & Modals

fn draw_drive_picker(f: &mut Frame, app: &App) {
    let area = centered_rect(60, 45, f.area());
    f.render_widget(Clear, area);

    let rows: Vec<Row> = app
        .drives
        .iter()
        .enumerate()
        .map(|(idx, d)| {
            let is_selected = idx == app.drive_selected_index;
            let percent = if d.total_space > 0 {
                ((d.free_space as f64 / d.total_space as f64) * 100.0) as u32
            } else {
                0
            };

            let style = if is_selected {
                Style::default().bg(COLOR_HIGHLIGHT_BG).fg(COLOR_ACCENT).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };

            Row::new(vec![
                Cell::from(format!("  {}:", d.letter)),
                Cell::from(d.label.clone()),
                Cell::from(format_size(d.free_space)),
                Cell::from(format_size(d.total_space)),
                Cell::from(format!("{}% free", percent)),
            ])
            .style(style)
        })
        .collect();

    let widths = [
        Constraint::Length(6),
        Constraint::Length(18),
        Constraint::Length(12),
        Constraint::Length(12),
        Constraint::Length(12),
    ];

    let table = Table::new(rows, widths)
        .header(
            Row::new(vec![" Drive", "Label", "Free", "Total", "Usage"])
                .style(Style::default().fg(COLOR_BLUE).add_modifier(Modifier::BOLD)),
        )
        .block(
            Block::default()
                .title(" 💾 Select Windows Drive (Press letter, j/k, or Enter) ")
                .title_style(Style::default().fg(COLOR_ACCENT).add_modifier(Modifier::BOLD))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(COLOR_ACCENT)),
        );

    f.render_widget(table, area);
}

fn draw_help_modal(f: &mut Frame) {
    let area = centered_rect(75, 75, f.area());
    f.render_widget(Clear, area);

    let help_text = vec![
        Line::from(vec![
            Span::styled(" 🧭 NAVIGATION", Style::default().fg(COLOR_BLUE).add_modifier(Modifier::BOLD)),
        ]),
        Line::from("  h / Left / Backspace : Go to parent directory"),
        Line::from("  l / Right / Enter     : Enter directory / Open file in default app"),
        Line::from("  j / Down             : Move cursor down"),
        Line::from("  k / Up               : Move cursor up"),
        Line::from("  gg / Home            : Jump to first item"),
        Line::from("  G / End              : Jump to last item"),
        Line::from("  Ctrl-d / PageDown    : Half / full page down"),
        Line::from("  Ctrl-u / PageUp      : Half / full page up"),
        Line::from("  H / L                : Navigate back / forward in history"),
        Line::from("  ~                    : Jump to User Profile (Home)"),
        Line::from(""),
        Line::from(vec![
            Span::styled(" 📁 FILE OPERATIONS", Style::default().fg(COLOR_GREEN).add_modifier(Modifier::BOLD)),
        ]),
        Line::from("  Space / v            : Toggle selection mark on current item"),
        Line::from("  V                    : Invert selection / Mark all items"),
        Line::from("  u                    : Unmark all items"),
        Line::from("  yy                   : Yank (copy) current file or marked files"),
        Line::from("  dd                   : Cut current file or marked files"),
        Line::from("  pp                   : Paste copied/cut items to current folder"),
        Line::from("  dD / Delete          : Permanently delete current or marked files"),
        Line::from("  r / cw / F2          : Rename selected item"),
        Line::from("  a                    : Create new file (touch)"),
        Line::from("  A                    : Create new directory (mkdir)"),
        Line::from("  yp                   : Copy full file path to Windows clipboard"),
        Line::from("  yn                   : Copy filename to Windows clipboard"),
        Line::from(""),
        Line::from(vec![
            Span::styled(" ⚡ POWERSHELL & WINDOWS TOOLS", Style::default().fg(COLOR_YELLOW).add_modifier(Modifier::BOLD)),
        ]),
        Line::from("  S                    : Launch interactive PowerShell shell in folder"),
        Line::from("  ! or :ps <cmd>       : Run PowerShell cmdlet and view output"),
        Line::from("  d or gd              : Windows Drive Switcher (C:, D:, F:, etc.)"),
        Line::from("  e                    : Open in Editor ($env:EDITOR / Notepad / VS Code)"),
        Line::from("  E                    : Reveal in Windows File Explorer"),
        Line::from("  zh / . / Ctrl-h      : Toggle hidden / system files"),
        Line::from("  s / o                : Cycle sort field / toggle direction"),
        Line::from("  /                    : Live search / filter directory"),
        Line::from("  q / Q                : Quit (q saves folder for PowerShell auto-cd)"),
        Line::from(""),
        Line::from(vec![
            Span::styled(" 🖱️ MOUSE CONTROLS", Style::default().fg(COLOR_PURPLE).add_modifier(Modifier::BOLD)),
        ]),
        Line::from("  Left Click           : Select file or directory"),
        Line::from("  Double Click         : Enter directory / open file in default app"),
        Line::from("  Right Click          : Windows Context Menu (Open, Edit, Explorer, Properties...)"),
        Line::from("  Parent Column Click  : Jump into parent sibling directory"),
        Line::from("  Scroll Wheel         : Scroll up / down through directory list"),
        Line::from(""),
        Line::from(vec![
            Span::styled("Press Esc or q to close this help screen", Style::default().fg(COLOR_MUTED)),
        ]),
    ];

    let p = Paragraph::new(help_text)
        .block(
            Block::default()
                .title(" 📖 PowerRanger Keyboard Cheatsheet ")
                .title_style(Style::default().fg(COLOR_ACCENT).add_modifier(Modifier::BOLD))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(COLOR_ACCENT)),
        )
        .wrap(Wrap { trim: false });

    f.render_widget(p, area);
}

fn draw_confirm_modal(f: &mut Frame, title: &str, message: &str) {
    let area = centered_rect(50, 25, f.area());
    f.render_widget(Clear, area);

    let text = vec![
        Line::from(""),
        Line::from(Span::styled(format!("  {}", message), Style::default().fg(Color::White))),
        Line::from(""),
        Line::from(vec![
            Span::styled("  [Y] Yes    ", Style::default().fg(COLOR_GREEN).add_modifier(Modifier::BOLD)),
            Span::styled("[N] No / Esc", Style::default().fg(COLOR_RED).add_modifier(Modifier::BOLD)),
        ]),
    ];

    let p = Paragraph::new(text).block(
        Block::default()
            .title(format!(" ⚠️ {} ", title))
            .title_style(Style::default().fg(COLOR_YELLOW).add_modifier(Modifier::BOLD))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(COLOR_YELLOW)),
    );

    f.render_widget(p, area);
}

fn draw_input_modal(f: &mut Frame, title: &str, value: &str, cursor_pos: usize, action: &PromptAction) {
    let area = centered_rect(55, 20, f.area());
    f.render_widget(Clear, area);

    let prompt_label = match action {
        PromptAction::NewFile => "File name:",
        PromptAction::NewDirectory => "Folder name:",
        PromptAction::Rename(_) => "New name:",
        PromptAction::Command => "Command:",
    };

    let (before_cursor, after_cursor) = if cursor_pos <= value.len() {
        (&value[..cursor_pos], &value[cursor_pos..])
    } else {
        (value, "")
    };

    let text = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(format!("  {} ", prompt_label), Style::default().fg(COLOR_BLUE).add_modifier(Modifier::BOLD)),
            Span::styled(before_cursor, Style::default().fg(Color::White)),
            Span::styled("▍", Style::default().fg(COLOR_ACCENT)),
            Span::styled(after_cursor, Style::default().fg(Color::White)),
        ]),
        Line::from(""),
        Line::from(Span::styled("  Enter: Confirm  │  Esc: Cancel", Style::default().fg(COLOR_MUTED))),
    ];

    let p = Paragraph::new(text).block(
        Block::default()
            .title(format!(" ✏️ {} ", title))
            .title_style(Style::default().fg(COLOR_ACCENT).add_modifier(Modifier::BOLD))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(COLOR_ACCENT)),
    );

    f.render_widget(p, area);
}

fn draw_message_modal(f: &mut Frame, title: &str, lines: &[String], scroll: usize) {
    let area = centered_rect(80, 80, f.area());
    f.render_widget(Clear, area);

    let display_lines: Vec<Line> = lines
        .iter()
        .skip(scroll)
        .take(area.height.saturating_sub(4) as usize)
        .map(|l| Line::from(Span::styled(format!("  {}", l), Style::default().fg(Color::White))))
        .collect();

    let p = Paragraph::new(display_lines)
        .block(
            Block::default()
                .title(format!(" 📜 {} (Esc/q to close) ", title))
                .title_style(Style::default().fg(COLOR_BLUE).add_modifier(Modifier::BOLD))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(COLOR_BLUE)),
        );

    f.render_widget(p, area);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn draw_context_menu(f: &mut Frame, app: &App, selected_index: usize, x: u16, y: u16) {
    let menu_w = 34u16;
    let menu_h = 9u16;

    let target_name = app
        .selected_entry()
        .map(|e| {
            if e.name.len() > 18 {
                format!("{}...", &e.name[..15])
            } else {
                e.name.clone()
            }
        })
        .unwrap_or_else(|| "Item".to_string());

    let area = Rect {
        x: x.min(f.area().width.saturating_sub(menu_w)),
        y: y.min(f.area().height.saturating_sub(menu_h)),
        width: menu_w.min(f.area().width),
        height: menu_h.min(f.area().height),
    };

    f.render_widget(Clear, area);

    let actions = [
        ("1", "Open with Default App", "↵"),
        ("2", "Open in Editor", "e"),
        ("3", "Show in Windows Explorer", "E"),
        ("4", "Windows Properties...", "p"),
        ("5", "Copy Full Path", "yp"),
        ("6", "Rename", "r"),
        ("7", "Delete", "Del"),
    ];

    let items: Vec<ListItem> = actions
        .iter()
        .enumerate()
        .map(|(idx, (num, label, key_hint))| {
            let is_selected = idx == selected_index;
            let style = if is_selected {
                Style::default().bg(COLOR_HIGHLIGHT_BG).fg(COLOR_ACCENT).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };

            let line = Line::from(vec![
                Span::styled(format!(" {}. ", num), Style::default().fg(COLOR_YELLOW)),
                Span::styled(format!("{:<20} ", label), style),
                Span::styled(format!("{:>4} ", key_hint), Style::default().fg(COLOR_MUTED)),
            ]);

            ListItem::new(line).style(style)
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .title(format!(" 🗔 {} ", target_name))
            .title_style(Style::default().fg(COLOR_ACCENT).add_modifier(Modifier::BOLD))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(COLOR_ACCENT)),
    );

    f.render_widget(list, area);
}
