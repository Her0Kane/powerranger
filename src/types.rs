use std::path::PathBuf;
use chrono::{DateTime, Local};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    Name,
    Size,
    Modified,
    Extension,
}

impl SortField {
    pub fn name(&self) -> &'static str {
        match self {
            SortField::Name => "Name",
            SortField::Size => "Size",
            SortField::Modified => "Modified",
            SortField::Extension => "Extension",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorHint {
    Directory,
    Executable,
    Archive,
    Code,
    Document,
    Media,
    Default,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    pub is_readonly: bool,
    pub size: u64,
    pub modified: Option<DateTime<Local>>,
    pub extension: String,
    pub icon: &'static str,
    pub color_hint: ColorHint,
}

#[derive(Debug, Clone)]
pub enum PreviewContent {
    Directory {
        items: Vec<(String, &'static str, bool)>, // (name, icon, is_dir)
        total_count: usize,
    },
    Text {
        lines: Vec<String>,
        total_lines: usize,
        detected_lang: String,
    },
    Hex {
        lines: Vec<String>,
        size: u64,
    },
    Zip {
        items: Vec<String>,
        total_count: usize,
    },
    MediaInfo {
        title: String,
        details: Vec<(String, String)>,
    },
    Empty,
    Error(String),
}

#[derive(Debug, Clone)]
pub enum ClipboardAction {
    Copy(Vec<PathBuf>),
    Cut(Vec<PathBuf>),
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeleteFiles(Vec<PathBuf>),
    Paste {
        sources: Vec<PathBuf>,
        target_dir: PathBuf,
        is_cut: bool,
    },
}

#[derive(Debug, Clone)]
pub enum PromptAction {
    NewFile,
    NewDirectory,
    Rename(PathBuf),
    Command,
}

#[derive(Debug, Clone)]
pub struct DriveInfo {
    pub letter: char,
    pub root: PathBuf,
    pub label: String,
    pub free_space: u64,
    pub total_space: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageType {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub enum AppMode {
    Normal,
    Filter,
    DrivePicker,
    Help,
    Confirm {
        title: String,
        message: String,
        action: ConfirmAction,
    },
    InputPrompt {
        title: String,
        value: String,
        cursor_pos: usize,
        action: PromptAction,
    },
    MessageModal {
        title: String,
        lines: Vec<String>,
        scroll: usize,
    },
    ContextMenu {
        selected_index: usize,
        x: u16,
        y: u16,
    },
}
