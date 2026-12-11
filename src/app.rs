use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use crate::fs_utils::{
    copy_recursive, delete_entry, get_windows_drives, move_entry, read_directory,
};
use crate::preview::generate_preview;
use crate::shell::{
    copy_to_clipboard, open_default, open_in_editor, open_in_explorer, open_windows_properties,
    run_powershell_cmd,
};
use crate::types::{
    AppMode, ClipboardAction, ConfirmAction, DriveInfo, FileEntry, MessageType, PreviewContent,
    PromptAction, SortField,
};

pub struct App {
    pub current_dir: PathBuf,
    pub entries: Vec<FileEntry>,
    pub selected_index: usize,
    pub parent_dir: Option<PathBuf>,
    pub parent_entries: Vec<FileEntry>,
    pub parent_selected_index: usize,

    pub history: Vec<PathBuf>,
    pub history_idx: usize,

    pub preview: PreviewContent,
    pub marked_files: HashSet<PathBuf>,
    pub clipboard: Option<ClipboardAction>,

    pub show_hidden: bool,
    pub sort_by: SortField,
    pub sort_ascending: bool,
    pub filter_query: String,

    pub drives: Vec<DriveInfo>,
    pub drive_selected_index: usize,

    pub mode: AppMode,
    pub status_message: Option<(String, MessageType, Instant)>,
    pub pending_keys: String,

    pub should_quit: bool,
    pub choosedir_path: Option<PathBuf>,
    pub spawn_shell_requested: bool,
    pub last_click: Option<(Instant, usize, u16, u16)>,
    pub last_nav_key: Option<(KeyCode, Instant)>,
    pub last_auto_refresh: Instant,
}

impl App {
    pub fn new(initial_path: Option<PathBuf>, choosedir: Option<PathBuf>) -> Self {
        let current_dir = initial_path
            .and_then(|p| fs::canonicalize(&p).ok().or(Some(p)))
            .unwrap_or_else(|| {
                env::current_dir().unwrap_or_else(|_| PathBuf::from("C:\\"))
            });

        let mut app = Self {
            current_dir: current_dir.clone(),
            entries: Vec::new(),
            selected_index: 0,
            parent_dir: None,
            parent_entries: Vec::new(),
            parent_selected_index: 0,
            history: vec![current_dir.clone()],
            history_idx: 0,
            preview: PreviewContent::Empty,
            marked_files: HashSet::new(),
            clipboard: None,
            show_hidden: false,
            sort_by: SortField::Name,
            sort_ascending: true,
            filter_query: String::new(),
            drives: get_windows_drives(),
            drive_selected_index: 0,
            mode: AppMode::Normal,
            status_message: Some((
                "Welcome to PowerRanger! Press ? for help, d for drives, S for PowerShell".to_string(),
                MessageType::Info,
                Instant::now(),
            )),
            pending_keys: String::new(),
            should_quit: false,
            choosedir_path: choosedir,
            spawn_shell_requested: false,
            last_click: None,
            last_nav_key: None,
            last_auto_refresh: Instant::now(),
        };

        app.reload_all();
        app
    }

    pub fn set_status(&mut self, msg: String, msg_type: MessageType) {
        self.status_message = Some((msg, msg_type, Instant::now()));
    }

    pub fn selected_entry(&self) -> Option<&FileEntry> {
        let filtered = self.filtered_entries();
        if self.selected_index < filtered.len() {
            Some(filtered[self.selected_index])
        } else {
            None
        }
    }

    pub fn filtered_entries(&self) -> Vec<&FileEntry> {
        if self.filter_query.is_empty() {
            self.entries.iter().collect()
        } else {
            let query = self.filter_query.to_lowercase();
            self.entries
                .iter()
                .filter(|e| e.name.to_lowercase().contains(&query))
                .collect()
        }
    }

    pub fn tick(&mut self) {
        // Auto-refresh directory contents if modified externally
        if self.last_auto_refresh.elapsed() >= Duration::from_millis(500) {
            self.last_auto_refresh = Instant::now();
            if let AppMode::Normal = self.mode {
                let prev_selected_name = self.selected_entry().map(|e| e.name.clone());
                let old_count = self.entries.len();
                let new_entries = read_directory(
                    &self.current_dir,
                    self.show_hidden,
                    self.sort_by,
                    self.sort_ascending,
                );

                // Quick comparison: if length or entries changed, update smoothly
                let changed = new_entries.len() != old_count
                    || new_entries.iter().zip(self.entries.iter()).any(|(a, b)| a.name != b.name || a.size != b.size || a.modified != b.modified);

                if changed {
                    self.entries = new_entries;
                    if let Some(ref name) = prev_selected_name {
                        let filtered = self.filtered_entries();
                        if let Some(pos) = filtered.iter().position(|e| &e.name == name) {
                            self.selected_index = pos;
                        } else if self.selected_index >= filtered.len() && !filtered.is_empty() {
                            self.selected_index = filtered.len() - 1;
                        }
                    }
                    self.update_preview();
                }
            }
        }
    }

    pub fn reload_all(&mut self) {
        self.reload_current();
        self.reload_parent();
        self.update_preview();
    }

    pub fn reload_current(&mut self) {
        self.entries = read_directory(
            &self.current_dir,
            self.show_hidden,
            self.sort_by,
            self.sort_ascending,
        );
        let count = self.filtered_entries().len();
        if count == 0 {
            self.selected_index = 0;
        } else if self.selected_index >= count {
            self.selected_index = count - 1;
        }
    }

    pub fn reload_parent(&mut self) {
        self.parent_dir = self.current_dir.parent().map(|p| p.to_path_buf());
        if let Some(ref p) = self.parent_dir {
            self.parent_entries = read_directory(p, self.show_hidden, SortField::Name, true);
            let current_name = self
                .current_dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();

            self.parent_selected_index = self
                .parent_entries
                .iter()
                .position(|e| e.name.eq_ignore_ascii_case(&current_name))
                .unwrap_or(0);
        } else {
            self.parent_entries.clear();
            self.parent_selected_index = 0;
        }
    }

    pub fn update_preview(&mut self) {
        let entry = self.selected_entry().cloned();
        self.preview = generate_preview(entry.as_ref());
    }

    pub fn navigate_to(&mut self, path: PathBuf) {
        if !path.exists() {
            self.set_status(format!("Path does not exist: {}", path.display()), MessageType::Error);
            return;
        }

        let target = if path.is_file() {
            path.parent().map(|p| p.to_path_buf()).unwrap_or(path)
        } else {
            path
        };

        if self.current_dir != target {
            // Push to history
            if self.history_idx + 1 < self.history.len() {
                self.history.truncate(self.history_idx + 1);
            }
            self.history.push(target.clone());
            self.history_idx = self.history.len() - 1;

            self.current_dir = target;
            self.selected_index = 0;
            self.filter_query.clear();
            self.reload_all();
        }
    }

    pub fn navigate_parent(&mut self) {
        if let Some(parent) = self.current_dir.parent().map(|p| p.to_path_buf()) {
            let prev_name = self
                .current_dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();

            self.current_dir = parent;
            self.filter_query.clear();
            self.reload_all();

            // Place cursor on previous directory
            let filtered = self.filtered_entries();
            if let Some(pos) = filtered.iter().position(|e| e.name.eq_ignore_ascii_case(&prev_name)) {
                self.selected_index = pos;
            } else {
                self.selected_index = 0;
            }
            self.update_preview();
        }
    }

    pub fn enter_selected(&mut self) {
        if let Some(entry) = self.selected_entry().cloned() {
            if entry.is_dir {
                self.navigate_to(entry.path);
            } else {
                if let Err(e) = open_default(&entry.path) {
                    self.set_status(format!("Failed to open file: {}", e), MessageType::Error);
                } else {
                    self.set_status(format!("Opened {}", entry.name), MessageType::Success);
                }
            }
        }
    }

    pub fn move_cursor_up(&mut self, delta: usize) {
        let count = self.filtered_entries().len();
        if count == 0 {
            return;
        }
        if self.selected_index >= delta {
            self.selected_index -= delta;
        } else {
            self.selected_index = 0;
        }
        self.update_preview();
    }

    pub fn move_cursor_down(&mut self, delta: usize) {
        let count = self.filtered_entries().len();
        if count == 0 {
            return;
        }
        if self.selected_index + delta < count {
            self.selected_index += delta;
        } else {
            self.selected_index = count - 1;
        }
        self.update_preview();
    }

    pub fn cursor_home(&mut self) {
        self.selected_index = 0;
        self.update_preview();
    }

    pub fn cursor_end(&mut self) {
        let count = self.filtered_entries().len();
        if count > 0 {
            self.selected_index = count - 1;
            self.update_preview();
        }
    }

    pub fn history_back(&mut self) {
        if self.history_idx > 0 {
            self.history_idx -= 1;
            self.current_dir = self.history[self.history_idx].clone();
            self.selected_index = 0;
            self.filter_query.clear();
            self.reload_all();
            self.set_status(format!("History: {}", self.current_dir.display()), MessageType::Info);
        }
    }

    pub fn history_forward(&mut self) {
        if self.history_idx + 1 < self.history.len() {
            self.history_idx += 1;
            self.current_dir = self.history[self.history_idx].clone();
            self.selected_index = 0;
            self.filter_query.clear();
            self.reload_all();
            self.set_status(format!("History: {}", self.current_dir.display()), MessageType::Info);
        }
    }

    pub fn toggle_mark_current(&mut self) {
        if let Some(entry) = self.selected_entry().cloned() {
            if self.marked_files.contains(&entry.path) {
                self.marked_files.remove(&entry.path);
            } else {
                self.marked_files.insert(entry.path);
            }
            self.move_cursor_down(1);
        }
    }

    pub fn toggle_mark_all(&mut self) {
        let current_entries: Vec<PathBuf> = self.filtered_entries().iter().map(|e| e.path.clone()).collect();
        let all_marked = current_entries.iter().all(|p| self.marked_files.contains(p));

        if all_marked {
            for p in current_entries {
                self.marked_files.remove(&p);
            }
            self.set_status("Cleared marks".to_string(), MessageType::Info);
        } else {
            for p in current_entries {
                self.marked_files.insert(p);
            }
            self.set_status(format!("Marked {} items", self.marked_files.len()), MessageType::Success);
        }
    }

    pub fn unmark_all(&mut self) {
        self.marked_files.clear();
        self.set_status("Unmarked all files".to_string(), MessageType::Info);
    }

    pub fn yank_selected(&mut self) {
        let targets = if !self.marked_files.is_empty() {
            self.marked_files.iter().cloned().collect()
        } else if let Some(e) = self.selected_entry() {
            vec![e.path.clone()]
        } else {
            return;
        };

        let count = targets.len();
        self.clipboard = Some(ClipboardAction::Copy(targets));
        self.set_status(format!("Copied (yanked) {} item(s)", count), MessageType::Success);
    }

    pub fn cut_selected(&mut self) {
        let targets = if !self.marked_files.is_empty() {
            self.marked_files.iter().cloned().collect()
        } else if let Some(e) = self.selected_entry() {
            vec![e.path.clone()]
        } else {
            return;
        };

        let count = targets.len();
        self.clipboard = Some(ClipboardAction::Cut(targets));
        self.set_status(format!("Cut {} item(s)", count), MessageType::Warning);
    }

    pub fn request_paste(&mut self) {
        let (sources, is_cut) = match &self.clipboard {
            Some(ClipboardAction::Copy(srcs)) => (srcs.clone(), false),
            Some(ClipboardAction::Cut(srcs)) => (srcs.clone(), true),
            None => {
                self.set_status("Clipboard is empty".to_string(), MessageType::Warning);
                return;
            }
        };

        if sources.is_empty() {
            return;
        }

        let msg = format!(
            "Paste {} item(s) into '{}'?",
            sources.len(),
            self.current_dir.display()
        );

        self.mode = AppMode::Confirm {
            title: if is_cut { "Move Items" } else { "Copy Items" }.to_string(),
            message: msg,
            action: ConfirmAction::Paste {
                sources,
                target_dir: self.current_dir.clone(),
                is_cut,
            },
        };
    }

    pub fn execute_paste(&mut self, sources: Vec<PathBuf>, target_dir: PathBuf, is_cut: bool) {
        let mut success_count = 0;
        let mut errors = Vec::new();

        for src in sources {
            let file_name = match src.file_name() {
                Some(n) => n,
                None => continue,
            };
            let dst = target_dir.join(file_name);

            let res = if is_cut {
                move_entry(&src, &dst)
            } else {
                copy_recursive(&src, &dst)
            };

            match res {
                Ok(_) => success_count += 1,
                Err(e) => errors.push(format!("{}: {}", src.display(), e)),
            }
        }

        if is_cut {
            self.clipboard = None;
            self.marked_files.clear();
        }

        self.reload_all();

        if errors.is_empty() {
            self.set_status(
                format!("Successfully {} {} item(s)", if is_cut { "moved" } else { "copied" }, success_count),
                MessageType::Success,
            );
        } else {
            self.set_status(
                format!("Completed with errors: {}", errors.join("; ")),
                MessageType::Error,
            );
        }
    }

    pub fn request_delete(&mut self) {
        let targets: Vec<PathBuf> = if !self.marked_files.is_empty() {
            self.marked_files.iter().cloned().collect()
        } else if let Some(e) = self.selected_entry() {
            vec![e.path.clone()]
        } else {
            return;
        };

        if targets.is_empty() {
            return;
        }

        let msg = if targets.len() == 1 {
            format!("Delete '{}' permanently?", targets[0].file_name().unwrap_or_default().to_string_lossy())
        } else {
            format!("Delete {} marked items permanently?", targets.len())
        };

        self.mode = AppMode::Confirm {
            title: "Confirm Delete".to_string(),
            message: msg,
            action: ConfirmAction::DeleteFiles(targets),
        };
    }

    pub fn execute_delete(&mut self, targets: Vec<PathBuf>) {
        let mut count = 0;
        let mut errors = Vec::new();

        for target in targets {
            self.marked_files.remove(&target);
            match delete_entry(&target) {
                Ok(_) => count += 1,
                Err(e) => errors.push(format!("{}: {}", target.display(), e)),
            }
        }

        self.reload_all();

        if errors.is_empty() {
            self.set_status(format!("Deleted {} item(s)", count), MessageType::Success);
        } else {
            self.set_status(format!("Delete errors: {}", errors.join("; ")), MessageType::Error);
        }
    }

    pub fn cycle_sort(&mut self) {
        self.sort_by = match self.sort_by {
            SortField::Name => SortField::Size,
            SortField::Size => SortField::Modified,
            SortField::Modified => SortField::Extension,
            SortField::Extension => SortField::Name,
        };
        self.reload_all();
        self.set_status(format!("Sort by: {}", self.sort_by.name()), MessageType::Info);
    }

    pub fn toggle_sort_direction(&mut self) {
        self.sort_ascending = !self.sort_ascending;
        self.reload_all();
        self.set_status(
            format!("Sort direction: {}", if self.sort_ascending { "Ascending" } else { "Descending" }),
            MessageType::Info,
        );
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.reload_all();
        self.set_status(
            format!("Hidden files: {}", if self.show_hidden { "Visible" } else { "Hidden" }),
            MessageType::Info,
        );
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        // Only process key press events (ignore key releases to prevent duplicate inputs)
        if key.kind == KeyEventKind::Release {
            return;
        }

        // Directional debouncing: ensure single distinct key presses count as 1 exact actionable step
        // while maintaining instant responsiveness (40ms debounce window).
        let is_directional = matches!(
            key.code,
            KeyCode::Char('j')
                | KeyCode::Char('k')
                | KeyCode::Char('h')
                | KeyCode::Char('l')
                | KeyCode::Down
                | KeyCode::Up
                | KeyCode::Left
                | KeyCode::Right
        );

        if is_directional {
            let now = Instant::now();
            if let Some((prev_code, prev_time)) = self.last_nav_key {
                if prev_code == key.code && now.duration_since(prev_time) < Duration::from_millis(40) {
                    return;
                }
            }
            self.last_nav_key = Some((key.code, now));
        } else {
            self.last_nav_key = None;
        }

        match &mut self.mode {
            AppMode::Normal => self.handle_normal_key(key),
            AppMode::Filter => self.handle_filter_key(key),
            AppMode::DrivePicker => self.handle_drive_picker_key(key),
            AppMode::Help => self.handle_help_key(key),
            AppMode::Confirm { .. } => self.handle_confirm_key(key),
            AppMode::InputPrompt { .. } => self.handle_prompt_key(key),
            AppMode::MessageModal { .. } => self.handle_message_modal_key(key),
            AppMode::ContextMenu { .. } => self.handle_context_menu_key(key),
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        // Handle Ctrl combinations
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('d') => self.move_cursor_down(10),
                KeyCode::Char('u') => self.move_cursor_up(10),
                KeyCode::Char('h') => self.toggle_hidden(),
                KeyCode::Char('c') => {
                    self.pending_keys.clear();
                    self.set_status("Cancelled".to_string(), MessageType::Info);
                }
                _ => {}
            }
            return;
        }

        // Handle multi-key pending sequences
        if !self.pending_keys.is_empty() {
            let chord = format!("{}{}", self.pending_keys, match key.code {
                KeyCode::Char(c) => c.to_string(),
                _ => String::new(),
            });
            self.pending_keys.clear();

            match chord.as_str() {
                "gg" => self.cursor_home(),
                "gd" => {
                    self.drives = get_windows_drives();
                    self.drive_selected_index = 0;
                    self.mode = AppMode::DrivePicker;
                }
                "gh" => {
                    if let Ok(profile) = env::var("USERPROFILE") {
                        self.navigate_to(PathBuf::from(profile));
                    }
                }
                "yy" => self.yank_selected(),
                "yp" => {
                    if let Some(e) = self.selected_entry() {
                        let path_str = e.path.to_string_lossy().to_string();
                        if let Ok(_) = copy_to_clipboard(&path_str) {
                            self.set_status(format!("Copied path to clipboard: {}", path_str), MessageType::Success);
                        }
                    }
                }
                "yn" => {
                    if let Some(e) = self.selected_entry() {
                        if let Ok(_) = copy_to_clipboard(&e.name) {
                            self.set_status(format!("Copied name to clipboard: {}", e.name), MessageType::Success);
                        }
                    }
                }
                "dd" => self.cut_selected(),
                "dD" => self.request_delete(),
                "pp" => self.request_paste(),
                "zh" => self.toggle_hidden(),
                "cw" => {
                    if let Some(e) = self.selected_entry().cloned() {
                        self.mode = AppMode::InputPrompt {
                            title: format!("Rename '{}'", e.name),
                            value: e.name.clone(),
                            cursor_pos: e.name.len(),
                            action: PromptAction::Rename(e.path),
                        };
                    }
                }
                _ => {}
            }
            return;
        }

        // Single key commands
        match key.code {
            KeyCode::Char('q') => {
                self.quit(true);
            }
            KeyCode::Char('Q') => {
                self.quit(false);
            }
            KeyCode::Char('j') | KeyCode::Down => self.move_cursor_down(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_cursor_up(1),
            KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace => self.navigate_parent(),
            KeyCode::Char('l') | KeyCode::Right | KeyCode::Enter => self.enter_selected(),

            KeyCode::Char('G') | KeyCode::End => self.cursor_end(),
            KeyCode::Home => self.cursor_home(),
            KeyCode::PageDown => self.move_cursor_down(15),
            KeyCode::PageUp => self.move_cursor_up(15),

            KeyCode::Char('H') => self.history_back(),
            KeyCode::Char('L') => self.history_forward(),

            KeyCode::Char('~') => {
                if let Ok(profile) = env::var("USERPROFILE") {
                    self.navigate_to(PathBuf::from(profile));
                }
            }

            KeyCode::Char(' ') | KeyCode::Char('v') => self.toggle_mark_current(),
            KeyCode::Char('V') => self.toggle_mark_all(),
            KeyCode::Char('u') => self.unmark_all(),

            KeyCode::Char('r') | KeyCode::F(2) => {
                if let Some(e) = self.selected_entry().cloned() {
                    self.mode = AppMode::InputPrompt {
                        title: format!("Rename '{}'", e.name),
                        value: e.name.clone(),
                        cursor_pos: e.name.len(),
                        action: PromptAction::Rename(e.path),
                    };
                }
            }

            KeyCode::Char('a') => {
                self.mode = AppMode::InputPrompt {
                    title: "Create New File".to_string(),
                    value: String::new(),
                    cursor_pos: 0,
                    action: PromptAction::NewFile,
                };
            }

            KeyCode::Char('A') => {
                self.mode = AppMode::InputPrompt {
                    title: "Create New Directory".to_string(),
                    value: String::new(),
                    cursor_pos: 0,
                    action: PromptAction::NewDirectory,
                };
            }

            KeyCode::Delete => self.request_delete(),

            KeyCode::Char('s') => self.cycle_sort(),
            KeyCode::Char('o') => self.toggle_sort_direction(),

            KeyCode::Char('S') => {
                // Spawn interactive PowerShell in current directory
                self.spawn_shell_requested = true;
            }

            KeyCode::Char('e') => {
                if let Some(e) = self.selected_entry() {
                    if let Err(err) = open_in_editor(&e.path) {
                        self.set_status(format!("Editor error: {}", err), MessageType::Error);
                    }
                }
            }

            KeyCode::Char('E') => {
                if let Err(err) = open_in_explorer(&self.current_dir) {
                    self.set_status(format!("Explorer error: {}", err), MessageType::Error);
                }
            }

            KeyCode::Char('d') => {
                self.drives = get_windows_drives();
                self.drive_selected_index = 0;
                self.mode = AppMode::DrivePicker;
            }

            KeyCode::Char('/') => {
                self.mode = AppMode::Filter;
            }

            KeyCode::Char(':') => {
                self.mode = AppMode::InputPrompt {
                    title: "Command".to_string(),
                    value: String::new(),
                    cursor_pos: 0,
                    action: PromptAction::Command,
                };
            }

            KeyCode::Char('!') => {
                self.mode = AppMode::InputPrompt {
                    title: "Run PowerShell Command".to_string(),
                    value: String::new(),
                    cursor_pos: 0,
                    action: PromptAction::Command,
                };
            }

            KeyCode::Char('?') => {
                self.mode = AppMode::Help;
            }

            KeyCode::Char('.') => self.toggle_hidden(),

            // Prefix keys for chords
            KeyCode::Char(c @ ('g' | 'y' | 'p' | 'z' | 'c')) => {
                self.pending_keys.push(c);
            }

            KeyCode::Esc => {
                if !self.filter_query.is_empty() {
                    self.filter_query.clear();
                    self.selected_index = 0;
                    self.reload_all();
                    self.set_status("Filter cleared".to_string(), MessageType::Info);
                }
            }

            _ => {}
        }
    }

    fn handle_filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.mode = AppMode::Normal;
            }
            KeyCode::Enter => {
                self.mode = AppMode::Normal;
            }
            KeyCode::Backspace => {
                self.filter_query.pop();
                self.selected_index = 0;
                self.update_preview();
            }
            KeyCode::Char(c) => {
                self.filter_query.push(c);
                self.selected_index = 0;
                self.update_preview();
            }
            _ => {}
        }
    }

    fn handle_drive_picker_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.mode = AppMode::Normal;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.drive_selected_index > 0 {
                    self.drive_selected_index -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.drive_selected_index + 1 < self.drives.len() {
                    self.drive_selected_index += 1;
                }
            }
            KeyCode::Enter => {
                if let Some(drive) = self.drives.get(self.drive_selected_index).cloned() {
                    self.mode = AppMode::Normal;
                    self.navigate_to(drive.root);
                }
            }
            KeyCode::Char(c) => {
                let upper = c.to_ascii_uppercase();
                if let Some(drive) = self.drives.iter().find(|d| d.letter == upper).cloned() {
                    self.mode = AppMode::Normal;
                    self.navigate_to(drive.root);
                }
            }
            _ => {}
        }
    }

    fn handle_help_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') | KeyCode::Enter => {
                self.mode = AppMode::Normal;
            }
            _ => {}
        }
    }

    fn handle_confirm_key(&mut self, key: KeyEvent) {
        let (action, confirmed) = match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                if let AppMode::Confirm { action, .. } = &self.mode {
                    (Some(action.clone()), true)
                } else {
                    (None, false)
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => (None, false),
            _ => return,
        };

        self.mode = AppMode::Normal;

        if confirmed {
            if let Some(act) = action {
                match act {
                    ConfirmAction::DeleteFiles(targets) => self.execute_delete(targets),
                    ConfirmAction::Paste {
                        sources,
                        target_dir,
                        is_cut,
                    } => self.execute_paste(sources, target_dir, is_cut),
                }
            }
        } else {
            self.set_status("Action cancelled".to_string(), MessageType::Info);
        }
    }

    fn handle_prompt_key(&mut self, key: KeyEvent) {
        if let AppMode::InputPrompt {
            ref mut value,
            ref mut cursor_pos,
            ref action,
            ..
        } = self.mode
        {
            match key.code {
                KeyCode::Esc => {
                    self.mode = AppMode::Normal;
                    return;
                }
                KeyCode::Left => {
                    if *cursor_pos > 0 {
                        *cursor_pos -= 1;
                    }
                    return;
                }
                KeyCode::Right => {
                    if *cursor_pos < value.len() {
                        *cursor_pos += 1;
                    }
                    return;
                }
                KeyCode::Home => {
                    *cursor_pos = 0;
                    return;
                }
                KeyCode::End => {
                    *cursor_pos = value.len();
                    return;
                }
                KeyCode::Backspace => {
                    if *cursor_pos > 0 && !value.is_empty() {
                        value.remove(*cursor_pos - 1);
                        *cursor_pos -= 1;
                    }
                    return;
                }
                KeyCode::Delete => {
                    if *cursor_pos < value.len() {
                        value.remove(*cursor_pos);
                    }
                    return;
                }
                KeyCode::Char(c) => {
                    value.insert(*cursor_pos, c);
                    *cursor_pos += 1;
                    return;
                }
                KeyCode::Enter => {
                    let text = value.trim().to_string();
                    let act = action.clone();
                    self.mode = AppMode::Normal;
                    self.execute_prompt_action(act, text);
                    return;
                }
                _ => {}
            }
        }
    }

    fn execute_prompt_action(&mut self, action: PromptAction, input: String) {
        if input.is_empty() {
            return;
        }

        match action {
            PromptAction::NewFile => {
                let target = self.current_dir.join(&input);
                if target.exists() {
                    self.set_status("File already exists".to_string(), MessageType::Warning);
                } else {
                    match fs::File::create(&target) {
                        Ok(_) => {
                            self.filter_query.clear();
                            self.reload_all();
                            let filtered = self.filtered_entries();
                            if let Some(pos) = filtered.iter().position(|e| e.name == input) {
                                self.selected_index = pos;
                                self.update_preview();
                            }
                            self.set_status(format!("Created file: {}", input), MessageType::Success);
                        }
                        Err(e) => {
                            self.set_status(format!("Failed to create file: {}", e), MessageType::Error);
                        }
                    }
                }
            }
            PromptAction::NewDirectory => {
                let target = self.current_dir.join(&input);
                if target.exists() {
                    self.set_status("Directory already exists".to_string(), MessageType::Warning);
                } else {
                    match fs::create_dir_all(&target) {
                        Ok(_) => {
                            self.filter_query.clear();
                            self.reload_all();
                            let filtered = self.filtered_entries();
                            if let Some(pos) = filtered.iter().position(|e| e.name == input) {
                                self.selected_index = pos;
                                self.update_preview();
                            }
                            self.set_status(format!("Created directory: {}", input), MessageType::Success);
                        }
                        Err(e) => {
                            self.set_status(format!("Failed to create dir: {}", e), MessageType::Error);
                        }
                    }
                }
            }
            PromptAction::Rename(old_path) => {
                let new_path = self.current_dir.join(&input);
                if new_path.exists() && new_path != old_path {
                    self.set_status("Target name already exists".to_string(), MessageType::Error);
                } else {
                    match fs::rename(&old_path, &new_path) {
                        Ok(_) => {
                            self.reload_all();
                            let filtered = self.filtered_entries();
                            if let Some(pos) = filtered.iter().position(|e| e.name == input) {
                                self.selected_index = pos;
                                self.update_preview();
                            }
                            self.set_status(format!("Renamed to {}", input), MessageType::Success);
                        }
                        Err(e) => {
                            self.set_status(format!("Rename failed: {}", e), MessageType::Error);
                        }
                    }
                }
            }
            PromptAction::Command => {
                let cmd = input.trim();
                if cmd.starts_with("cd ") {
                    let path_arg = cmd[3..].trim();
                    let target = if path_arg == "~" {
                        env::var("USERPROFILE").map(PathBuf::from).unwrap_or(self.current_dir.clone())
                    } else {
                        self.current_dir.join(path_arg)
                    };
                    self.navigate_to(target);
                } else if cmd == "q" || cmd == "quit" {
                    self.quit(true);
                } else if cmd == "q!" {
                    self.quit(false);
                } else if cmd == "shell" || cmd == "powershell" || cmd == "pwsh" {
                    self.spawn_shell_requested = true;
                } else if cmd == "help" {
                    self.mode = AppMode::Help;
                } else if cmd == "drives" {
                    self.drives = get_windows_drives();
                    self.drive_selected_index = 0;
                    self.mode = AppMode::DrivePicker;
                } else {
                    // Execute as PowerShell command
                    let (success, lines) = run_powershell_cmd(&self.current_dir, cmd);
                    self.mode = AppMode::MessageModal {
                        title: format!("PowerShell: {}", cmd),
                        lines,
                        scroll: 0,
                    };
                    if !success {
                        self.set_status("Command finished with errors".to_string(), MessageType::Warning);
                    }
                }
            }
        }
    }

    fn handle_message_modal_key(&mut self, key: KeyEvent) {
        if let AppMode::MessageModal { ref mut scroll, ref lines, .. } = self.mode {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => {
                    self.mode = AppMode::Normal;
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    if *scroll > 0 {
                        *scroll -= 1;
                    }
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if *scroll + 1 < lines.len() {
                        *scroll += 1;
                    }
                }
                KeyCode::PageUp => {
                    if *scroll >= 10 {
                        *scroll -= 10;
                    } else {
                        *scroll = 0;
                    }
                }
                KeyCode::PageDown => {
                    if *scroll + 10 < lines.len() {
                        *scroll += 10;
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_context_menu_key(&mut self, key: KeyEvent) {
        if let AppMode::ContextMenu { selected_index, x, y } = self.mode {
            let total_actions = 7;
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    self.mode = AppMode::Normal;
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    let new_idx = if selected_index > 0 {
                        selected_index - 1
                    } else {
                        total_actions - 1
                    };
                    self.mode = AppMode::ContextMenu {
                        selected_index: new_idx,
                        x,
                        y,
                    };
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    let new_idx = if selected_index + 1 < total_actions {
                        selected_index + 1
                    } else {
                        0
                    };
                    self.mode = AppMode::ContextMenu {
                        selected_index: new_idx,
                        x,
                        y,
                    };
                }
                KeyCode::Enter => {
                    self.mode = AppMode::Normal;
                    self.execute_context_menu_action(selected_index);
                }
                KeyCode::Char(c) => match c {
                    '1' | 'o' => {
                        self.mode = AppMode::Normal;
                        self.execute_context_menu_action(0);
                    }
                    '2' | 'e' => {
                        self.mode = AppMode::Normal;
                        self.execute_context_menu_action(1);
                    }
                    '3' | 'E' => {
                        self.mode = AppMode::Normal;
                        self.execute_context_menu_action(2);
                    }
                    '4' | 'p' => {
                        self.mode = AppMode::Normal;
                        self.execute_context_menu_action(3);
                    }
                    '5' | 'y' => {
                        self.mode = AppMode::Normal;
                        self.execute_context_menu_action(4);
                    }
                    '6' | 'r' => {
                        self.mode = AppMode::Normal;
                        self.execute_context_menu_action(5);
                    }
                    '7' | 'd' => {
                        self.mode = AppMode::Normal;
                        self.execute_context_menu_action(6);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    pub fn execute_context_menu_action(&mut self, action_index: usize) {
        match action_index {
            0 => {
                // Open with Default Windows app
                self.enter_selected();
            }
            1 => {
                // Open in Editor
                if let Some(entry) = self.selected_entry().cloned() {
                    if let Err(e) = open_in_editor(&entry.path) {
                        self.set_status(format!("Editor error: {}", e), MessageType::Error);
                    } else {
                        self.set_status(format!("Opened in editor: {}", entry.name), MessageType::Success);
                    }
                }
            }
            2 => {
                // Show in Windows Explorer
                if let Some(entry) = self.selected_entry().cloned() {
                    let target_path = if entry.is_dir { &entry.path } else { entry.path.parent().unwrap_or(&self.current_dir) };
                    if let Err(e) = open_in_explorer(target_path) {
                        self.set_status(format!("Explorer error: {}", e), MessageType::Error);
                    } else {
                        self.set_status("Revealed in Windows Explorer".to_string(), MessageType::Success);
                    }
                }
            }
            3 => {
                // Windows Properties dialog
                if let Some(entry) = self.selected_entry().cloned() {
                    if let Err(e) = open_windows_properties(&entry.path) {
                        self.set_status(format!("Properties error: {}", e), MessageType::Error);
                    } else {
                        self.set_status(format!("Opened Properties for {}", entry.name), MessageType::Info);
                    }
                }
            }
            4 => {
                // Copy Full Path
                if let Some(entry) = self.selected_entry().cloned() {
                    let path_str = entry.path.to_string_lossy().to_string();
                    if let Ok(_) = copy_to_clipboard(&path_str) {
                        self.set_status(format!("Copied path to clipboard: {}", path_str), MessageType::Success);
                    }
                }
            }
            5 => {
                // Rename
                if let Some(entry) = self.selected_entry().cloned() {
                    self.mode = AppMode::InputPrompt {
                        title: format!("Rename '{}'", entry.name),
                        value: entry.name.clone(),
                        cursor_pos: entry.name.len(),
                        action: PromptAction::Rename(entry.path),
                    };
                }
            }
            6 => {
                // Delete
                self.request_delete();
            }
            _ => {}
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent, width: u16, height: u16) {
        match mouse.kind {
            MouseEventKind::ScrollDown => {
                if let AppMode::Normal = self.mode {
                    self.move_cursor_down(3);
                }
            }
            MouseEventKind::ScrollUp => {
                if let AppMode::Normal = self.mode {
                    self.move_cursor_up(3);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let x = mouse.column;
                let y = mouse.row;

                // Check if in ContextMenu mode
                if let AppMode::ContextMenu { x: menu_x, y: menu_y, .. } = self.mode {
                    let menu_w = 34u16;
                    let menu_h = 10u16;
                    if x >= menu_x && x < menu_x + menu_w && y > menu_y && y <= menu_y + menu_h - 2 {
                        let clicked_action = (y - (menu_y + 1)) as usize;
                        if clicked_action < 7 {
                            self.mode = AppMode::Normal;
                            self.execute_context_menu_action(clicked_action);
                            return;
                        }
                    } else {
                        // Click outside closes context menu
                        self.mode = AppMode::Normal;
                        return;
                    }
                }

                // Check if in DrivePicker mode
                if let AppMode::DrivePicker = self.mode {
                    // Drive picker is centered: centered_rect(60, 45)
                    let p_w = (width as u32 * 60 / 100) as u16;
                    let p_h = (height as u32 * 45 / 100) as u16;
                    let p_x = (width.saturating_sub(p_w)) / 2;
                    let p_y = (height.saturating_sub(p_h)) / 2;

                    if x >= p_x && x < p_x + p_w && y >= p_y && y < p_y + p_h {
                        // Header is at p_y + 1 (border is at p_y, header at p_y + 1)
                        let row_start = p_y + 2;
                        if y >= row_start {
                            let clicked_idx = (y - row_start) as usize;
                            if clicked_idx < self.drives.len() {
                                let now = Instant::now();
                                let is_double = if let Some((prev_time, prev_idx, prev_x, prev_y)) = self.last_click {
                                    prev_idx == clicked_idx && prev_x == x && prev_y == y && now.duration_since(prev_time).as_millis() < 400
                                } else {
                                    false
                                };

                                self.drive_selected_index = clicked_idx;
                                if is_double {
                                    if let Some(drive) = self.drives.get(clicked_idx).cloned() {
                                        self.mode = AppMode::Normal;
                                        self.navigate_to(drive.root);
                                        self.last_click = None;
                                        return;
                                    }
                                }
                                self.last_click = Some((now, clicked_idx, x, y));
                            }
                        }
                    }
                    return;
                }

                // In Normal mode
                if let AppMode::Normal = self.mode {
                    // Header is 1 row (y = 0)
                    // Miller columns from y = 1 to y = height - 3
                    let columns_top = 1u16;
                    let columns_bottom = height.saturating_sub(2);

                    if y >= columns_top && y < columns_bottom {
                        let col_height = columns_bottom - columns_top;
                        let parent_w = (width as u32 * 20 / 100) as u16;
                        let current_w = (width as u32 * 35 / 100) as u16;

                        let parent_x_end = parent_w;
                        let current_x_end = parent_w + current_w;

                        // Click in parent column: single click to navigate into clicked parent folder
                        if x < parent_x_end {
                            let inner_y = y.saturating_sub(columns_top + 1); // Border is 1 row
                            let clicked_idx = inner_y as usize;
                            if clicked_idx < self.parent_entries.len() {
                                if let Some(parent_dir) = &self.parent_dir {
                                    let target = parent_dir.join(&self.parent_entries[clicked_idx].name);
                                    if target.is_dir() {
                                        self.navigate_to(target);
                                    }
                                }
                            }
                            return;
                        }

                        // Click in current column (middle column)
                        if x >= parent_x_end && x < current_x_end {
                            // Top border of list is at columns_top
                            // Items start at columns_top + 1
                            let inner_top = columns_top + 1;
                            let visible_height = col_height.saturating_sub(2) as usize;

                            if y >= inner_top && (y as usize) < inner_top as usize + visible_height {
                                let row_offset = (y - inner_top) as usize;

                                let filtered = self.filtered_entries();
                                let total_count = filtered.len();

                                let scroll_offset = if total_count <= visible_height {
                                    0
                                } else if self.selected_index >= visible_height {
                                    self.selected_index.saturating_sub(visible_height / 2)
                                } else {
                                    0
                                };

                                let target_idx = scroll_offset + row_offset;
                                if target_idx < total_count {
                                    let now = Instant::now();
                                    let is_double_click = if let Some((prev_time, prev_idx, _, _)) = self.last_click {
                                        prev_idx == target_idx
                                            && now.duration_since(prev_time).as_millis() < 500
                                    } else {
                                        false
                                    };

                                    self.selected_index = target_idx;
                                    self.update_preview();

                                    if is_double_click {
                                        self.enter_selected();
                                        self.last_click = None;
                                    } else {
                                        self.last_click = Some((now, target_idx, x, y));
                                    }
                                }
                            }
                            return;
                        }

                        // Click in preview column (right column): single click previews, double click enters
                        if x >= current_x_end {
                            let now = Instant::now();
                            if let Some((prev_time, prev_idx, _, _)) = self.last_click {
                                if prev_idx == self.selected_index
                                    && now.duration_since(prev_time).as_millis() < 500
                                {
                                    self.enter_selected();
                                    self.last_click = None;
                                    return;
                                }
                            }
                            self.last_click = Some((now, self.selected_index, x, y));
                        }
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                let x = mouse.column;
                let y = mouse.row;

                let columns_top = 1u16;
                let columns_bottom = height.saturating_sub(2);

                if y >= columns_top && y < columns_bottom {
                    let col_height = columns_bottom - columns_top;
                    let parent_w = (width as u32 * 20 / 100) as u16;
                    let current_w = (width as u32 * 35 / 100) as u16;

                    let parent_x_end = parent_w;
                    let current_x_end = parent_w + current_w;

                    // If right clicked on current column or preview, select the item and open context menu
                    if x >= parent_x_end && x < current_x_end {
                        let inner_top = columns_top + 1;
                        let visible_height = col_height.saturating_sub(2) as usize;

                        if y >= inner_top && (y as usize) < inner_top as usize + visible_height {
                            let row_offset = (y - inner_top) as usize;
                            let filtered = self.filtered_entries();
                            let total_count = filtered.len();

                            let scroll_offset = if total_count <= visible_height {
                                0
                            } else if self.selected_index >= visible_height {
                                self.selected_index.saturating_sub(visible_height / 2)
                            } else {
                                0
                            };

                            let target_idx = scroll_offset + row_offset;
                            if target_idx < total_count {
                                self.selected_index = target_idx;
                                self.update_preview();
                            }
                        }
                    }

                    // Open Context Menu popup positioned near mouse click
                    if self.selected_entry().is_some() {
                        let menu_w = 34u16;
                        let menu_h = 10u16;
                        let popup_x = if x + menu_w < width { x } else { width.saturating_sub(menu_w + 1) };
                        let popup_y = if y + menu_h < height { y } else { height.saturating_sub(menu_h + 1) };

                        self.mode = AppMode::ContextMenu {
                            selected_index: 0,
                            x: popup_x,
                            y: popup_y,
                        };
                    }
                }
            }
            _ => {}
        }
    }

    pub fn quit(&mut self, save_dir: bool) {
        if save_dir {
            if let Some(ref choosedir) = self.choosedir_path {
                let _ = fs::write(choosedir, self.current_dir.to_string_lossy().as_bytes());
            }
        }
        self.should_quit = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

    #[test]
    fn test_mouse_select_and_double_click() {
        let mut app = App::new(Some(PathBuf::from(".")), None);
        assert!(!app.entries.is_empty(), "Should have entries in workspace");

        let width = 100u16;
        let height = 30u16;

        // Middle column is from 20% to 55% of 100 -> x = 20 to 55
        // Rows inside start at y = 2
        let click_x = 30u16;
        let click_y_row0 = 2u16;

        let mouse_click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: click_x,
            row: click_y_row0,
            modifiers: KeyModifiers::empty(),
        };

        // Single click selects item 0
        app.handle_mouse(mouse_click, width, height);
        assert_eq!(app.selected_index, 0);

        // Click row 1
        let click_y_row1 = 3u16;
        let mouse_click_1 = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: click_x,
            row: click_y_row1,
            modifiers: KeyModifiers::empty(),
        };

        if app.filtered_entries().len() > 1 {
            app.handle_mouse(mouse_click_1, width, height);
            assert_eq!(app.selected_index, 1);
        }

        // Test mouse scrolling
        let scroll_down = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: click_x,
            row: click_y_row0,
            modifiers: KeyModifiers::empty(),
        };
        app.handle_mouse(scroll_down, width, height);
        // Position moved down or capped at max
        assert!(app.selected_index <= app.filtered_entries().len().saturating_sub(1));
    }

    #[test]
    fn test_directional_key_single_step() {
        let mut app = App::new(Some(PathBuf::from(".")), None);
        app.selected_index = 0;

        let press_down = KeyEvent {
            code: KeyCode::Down,
            modifiers: KeyModifiers::empty(),
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::empty(),
        };

        let release_down = KeyEvent {
            code: KeyCode::Down,
            modifiers: KeyModifiers::empty(),
            kind: KeyEventKind::Release,
            state: crossterm::event::KeyEventState::empty(),
        };

        // First press moves down by exactly 1
        app.handle_key(press_down);
        assert_eq!(app.selected_index, 1);

        // Release event is discarded (zero accidental duplicate movement)
        app.handle_key(release_down);
        assert_eq!(app.selected_index, 1);

        // Immediate duplicate within 40ms is ignored
        app.handle_key(press_down);
        assert_eq!(app.selected_index, 1);

        // After debounce interval, next single step registers cleanly
        std::thread::sleep(Duration::from_millis(50));
        app.handle_key(press_down);
        assert_eq!(app.selected_index, 2);
    }

    #[test]
    fn test_new_directory_and_file_instant_appearance() {
        let temp_dir = std::env::temp_dir().join("powerranger_instant_test");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        let mut app = App::new(Some(temp_dir.clone()), None);
        assert_eq!(app.entries.len(), 0);

        // Create folder via prompt action
        app.execute_prompt_action(PromptAction::NewDirectory, "my_new_folder".to_string());
        assert_eq!(app.entries.len(), 1);
        assert_eq!(app.entries[0].name, "my_new_folder");
        assert_eq!(app.selected_index, 0);

        // Create file via prompt action
        app.execute_prompt_action(PromptAction::NewFile, "a_new_file.rs".to_string());
        assert_eq!(app.entries.len(), 2);
        let selected = app.selected_entry().unwrap();
        assert_eq!(selected.name, "a_new_file.rs");

        // Clean up
        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_right_click_context_menu() {
        let mut app = App::new(Some(PathBuf::from(".")), None);
        assert!(!app.entries.is_empty());

        let width = 100u16;
        let height = 30u16;

        let right_click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 35,
            row: 4,
            modifiers: KeyModifiers::empty(),
        };

        app.handle_mouse(right_click, width, height);

        match app.mode {
            AppMode::ContextMenu { selected_index, x, y } => {
                assert_eq!(selected_index, 0);
                assert_eq!(x, 35);
                assert_eq!(y, 4);
            }
            _ => panic!("Expected ContextMenu mode after right click"),
        }

        // Test pressing 'q' closes context menu
        let key_q = KeyEvent {
            code: KeyCode::Char('q'),
            modifiers: KeyModifiers::empty(),
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::empty(),
        };
        app.handle_key(key_q);
        assert!(matches!(app.mode, AppMode::Normal));
    }
}

