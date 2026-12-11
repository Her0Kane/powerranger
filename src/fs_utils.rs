use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use chrono::{DateTime, Local};
use crate::types::{ColorHint, DriveInfo, FileEntry, SortField};

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDiskFreeSpaceExW(
        directory_name: *const u16,
        free_bytes_available: *mut u64,
        total_number_of_bytes: *mut u64,
        total_number_of_free_bytes: *mut u64,
    ) -> i32;

    fn GetVolumeInformationW(
        root_path_name: *const u16,
        volume_name_buffer: *mut u16,
        volume_name_size: u32,
        volume_serial_number: *mut u32,
        maximum_component_length: *mut u32,
        file_system_flags: *mut u32,
        file_system_name_buffer: *mut u16,
        file_system_name_size: u32,
    ) -> i32;

    fn GetFileAttributesW(file_name: *const u16) -> u32;
}

const FILE_ATTRIBUTE_READONLY: u32 = 0x00000001;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x00000002;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x00000004;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x00000020;
const INVALID_FILE_ATTRIBUTES: u32 = 0xFFFFFFFF;

pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    const TB: u64 = GB * 1024;

    if bytes >= TB {
        format!("{:.1} TB", bytes as f64 / TB as f64)
    } else if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

pub fn get_file_attributes_windows(path: &Path) -> (bool, bool, bool, bool) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
        if attrs != INVALID_FILE_ATTRIBUTES {
            let readonly = (attrs & FILE_ATTRIBUTE_READONLY) != 0;
            let hidden = (attrs & FILE_ATTRIBUTE_HIDDEN) != 0;
            let system = (attrs & FILE_ATTRIBUTE_SYSTEM) != 0;
            let archive = (attrs & FILE_ATTRIBUTE_ARCHIVE) != 0;
            return (readonly, hidden, system, archive);
        }
    }
    (false, false, false, false)
}

pub fn get_icon_and_color(name: &str, is_dir: bool, ext: &str) -> (&'static str, ColorHint) {
    if is_dir {
        let lower = name.to_lowercase();
        return match lower.as_str() {
            ".git" => ("", ColorHint::Directory),
            "node_modules" => ("", ColorHint::Directory),
            "target" | "build" | "dist" | "bin" => ("", ColorHint::Directory),
            "src" => ("󰈔", ColorHint::Directory),
            "docs" | "doc" => ("󰈙", ColorHint::Directory),
            _ => ("📁", ColorHint::Directory),
        };
    }

    let ext_lower = ext.to_lowercase();
    match ext_lower.as_str() {
        // Rust
        "rs" => ("🦀", ColorHint::Code),
        // PowerShell & Shell
        "ps1" | "psm1" | "psd1" => ("📜", ColorHint::Code),
        "sh" | "bash" | "zsh" | "fish" => ("🐚", ColorHint::Code),
        "bat" | "cmd" => ("⚙️", ColorHint::Executable),
        // Executables & Binaries
        "exe" | "msi" | "dll" | "so" | "dylib" | "sys" => ("🚀", ColorHint::Executable),
        // Archives
        "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" | "iso" => ("📦", ColorHint::Archive),
        // Web / Scripting
        "js" | "mjs" | "cjs" => ("🟨", ColorHint::Code),
        "ts" | "tsx" => ("🟦", ColorHint::Code),
        "jsx" => ("⚛️", ColorHint::Code),
        "py" | "pyw" => ("🐍", ColorHint::Code),
        "rb" => ("💎", ColorHint::Code),
        "go" => ("🔵", ColorHint::Code),
        "c" | "h" => ("🇨", ColorHint::Code),
        "cpp" | "cxx" | "cc" | "hpp" => ("➕", ColorHint::Code),
        "cs" => ("🔷", ColorHint::Code),
        "java" | "class" | "jar" => ("☕", ColorHint::Code),
        "html" | "htm" => ("🌐", ColorHint::Code),
        "css" | "scss" | "sass" | "less" => ("🎨", ColorHint::Code),
        "json" | "jsonc" => ("📋", ColorHint::Document),
        "toml" | "yaml" | "yml" | "xml" | "ini" | "cfg" | "conf" => ("⚙️", ColorHint::Document),
        // Documents
        "md" | "markdown" => ("📝", ColorHint::Document),
        "txt" | "log" => ("📄", ColorHint::Document),
        "pdf" => ("📕", ColorHint::Document),
        "doc" | "docx" => ("📘", ColorHint::Document),
        "xls" | "xlsx" | "csv" => ("📊", ColorHint::Document),
        "ppt" | "pptx" => ("📙", ColorHint::Document),
        // Images
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" => ("🖼️", ColorHint::Media),
        // Audio
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" => ("🎵", ColorHint::Media),
        // Video
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" => ("🎥", ColorHint::Media),
        // Fonts
        "ttf" | "otf" | "woff" | "woff2" => ("🔤", ColorHint::Default),
        _ => ("📄", ColorHint::Default),
    }
}

pub fn read_directory(
    path: &Path,
    show_hidden: bool,
    sort_by: SortField,
    sort_ascending: bool,
) -> Vec<FileEntry> {
    let mut entries = Vec::new();

    let read_dir = match fs::read_dir(path) {
        Ok(rd) => rd,
        Err(_) => return entries,
    };

    for item in read_dir.flatten() {
        let entry_path = item.path();
        let name = match item.file_name().into_string() {
            Ok(n) => n,
            Err(_) => continue,
        };

        let is_name_hidden = name.starts_with('.');
        let (readonly, win_hidden, _system, _archive) = get_file_attributes_windows(&entry_path);
        let is_hidden = is_name_hidden || win_hidden;

        if !show_hidden && is_hidden {
            continue;
        }

        let metadata = item.metadata().ok();
        let is_dir = metadata.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let is_symlink = metadata.as_ref().map(|m| m.file_type().is_symlink()).unwrap_or(false);
        let size = if is_dir { 0 } else { metadata.as_ref().map(|m| m.len()).unwrap_or(0) };
        let modified = metadata
            .and_then(|m| m.modified().ok())
            .map(|t| DateTime::<Local>::from(t));

        let extension = entry_path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();

        let (icon, color_hint) = get_icon_and_color(&name, is_dir, &extension);

        entries.push(FileEntry {
            name,
            path: entry_path,
            is_dir,
            is_symlink,
            is_hidden,
            is_readonly: readonly,
            size,
            modified,
            extension,
            icon,
            color_hint,
        });
    }

    // Sort entries: directories always on top unless sorting by size/ext if desired,
    // but ranger convention is dirs first, then files sorted according to sort_by.
    entries.sort_by(|a, b| {
        if a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir); // Directories first
        }

        let ordering = match sort_by {
            SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortField::Size => a.size.cmp(&b.size),
            SortField::Modified => {
                let a_time = a.modified.unwrap_or_else(|| DateTime::<Local>::from(SystemTime::UNIX_EPOCH));
                let b_time = b.modified.unwrap_or_else(|| DateTime::<Local>::from(SystemTime::UNIX_EPOCH));
                a_time.cmp(&b_time)
            }
            SortField::Extension => {
                let ext_cmp = a.extension.to_lowercase().cmp(&b.extension.to_lowercase());
                if ext_cmp.is_eq() {
                    a.name.to_lowercase().cmp(&b.name.to_lowercase())
                } else {
                    ext_cmp
                }
            }
        };

        if sort_ascending {
            ordering
        } else {
            ordering.reverse()
        }
    });

    entries
}

pub fn get_windows_drives() -> Vec<DriveInfo> {
    let mut drives = Vec::new();

    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        for letter in b'A'..=b'Z' {
            let letter_char = letter as char;
            let root_str = format!("{}:\\", letter_char);
            let root_path = PathBuf::from(&root_str);

            if root_path.exists() {
                let wide_path: Vec<u16> = OsStr::new(&root_str).encode_wide().chain(std::iter::once(0)).collect();

                let mut free_bytes_avail: u64 = 0;
                let mut total_bytes: u64 = 0;
                let mut total_free_bytes: u64 = 0;

                let success = unsafe {
                    GetDiskFreeSpaceExW(
                        wide_path.as_ptr(),
                        &mut free_bytes_avail,
                        &mut total_bytes,
                        &mut total_free_bytes,
                    )
                };

                let mut label_buffer = [0u16; 260];
                let label_success = unsafe {
                    GetVolumeInformationW(
                        wide_path.as_ptr(),
                        label_buffer.as_mut_ptr(),
                        label_buffer.len() as u32,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        0,
                    )
                };

                let label = if label_success != 0 {
                    let len = label_buffer.iter().position(|&c| c == 0).unwrap_or(0);
                    String::from_utf16_lossy(&label_buffer[..len])
                } else {
                    String::new()
                };

                let (free, total) = if success != 0 {
                    (free_bytes_avail, total_bytes)
                } else {
                    (0, 0)
                };

                drives.push(DriveInfo {
                    letter: letter_char,
                    root: root_path,
                    label: if label.is_empty() { "Local Disk".to_string() } else { label },
                    free_space: free,
                    total_space: total,
                });
            }
        }
    }

    #[cfg(not(windows))]
    {
        drives.push(DriveInfo {
            letter: '/',
            root: PathBuf::from("/"),
            label: "Root".to_string(),
            free_space: 0,
            total_space: 0,
        });
    }

    drives
}

pub fn get_git_branch(path: &Path) -> Option<String> {
    let mut current = Some(path);

    while let Some(dir) = current {
        let git_dir = dir.join(".git");
        if git_dir.exists() {
            if git_dir.is_dir() {
                let head_file = git_dir.join("HEAD");
                if let Ok(content) = fs::read_to_string(head_file) {
                    let content = content.trim();
                    if let Some(branch) = content.strip_prefix("ref: refs/heads/") {
                        return Some(branch.to_string());
                    } else if content.len() >= 7 {
                        return Some(content[..7].to_string());
                    }
                }
            } else if git_dir.is_file() {
                // Worktree or submodule
                if let Ok(content) = fs::read_to_string(git_dir) {
                    if let Some(git_path) = content.strip_prefix("gitdir:") {
                        let target_path = dir.join(git_path.trim()).join("HEAD");
                        if let Ok(head_content) = fs::read_to_string(target_path) {
                            let head_content = head_content.trim();
                            if let Some(branch) = head_content.strip_prefix("ref: refs/heads/") {
                                return Some(branch.to_string());
                            }
                        }
                    }
                }
            }
            return Some("git".to_string());
        }
        current = dir.parent();
    }

    None
}

pub fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        if !dst.exists() {
            fs::create_dir_all(dst)?;
        }
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let child_dst = dst.join(entry.file_name());
            copy_recursive(&entry.path(), &child_dst)?;
        }
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst)?;
    }
    Ok(())
}

pub fn move_entry(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Err(_) = fs::rename(src, dst) {
        // Fall back to copy and delete if cross-drive
        copy_recursive(src, dst)?;
        if src.is_dir() {
            fs::remove_dir_all(src)?;
        } else {
            fs::remove_file(src)?;
        }
    }
    Ok(())
}

pub fn delete_entry(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(500), "500 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1024 * 1024), "1.0 MB");
        assert_eq!(format_size(1024 * 1024 * 1024 * 5), "5.0 GB");
    }

    #[test]
    fn test_icons() {
        let (icon_rs, hint_rs) = get_icon_and_color("main.rs", false, "rs");
        assert_eq!(icon_rs, "🦀");
        assert_eq!(hint_rs, ColorHint::Code);

        let (icon_ps1, hint_ps1) = get_icon_and_color("script.ps1", false, "ps1");
        assert_eq!(icon_ps1, "📜");
        assert_eq!(hint_ps1, ColorHint::Code);

        let (icon_dir, hint_dir) = get_icon_and_color("folder", true, "");
        assert_eq!(icon_dir, "📁");
        assert_eq!(hint_dir, ColorHint::Directory);
    }

    #[test]
    fn test_drives_detection() {
        let drives = get_windows_drives();
        assert!(!drives.is_empty(), "Should discover at least one drive on Windows");
        println!("Discovered {} drives", drives.len());
        for d in &drives {
            println!("Drive {}: label='{}', free={}, total={}", d.letter, d.label, d.free_space, d.total_space);
        }
    }

    #[test]
    fn test_file_operations() {
        let temp_dir = std::env::temp_dir().join("powerranger_test_ops");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        let file_a = temp_dir.join("test_a.txt");
        fs::write(&file_a, "Hello PowerRanger").unwrap();

        let sub_dir = temp_dir.join("sub");
        let file_b = sub_dir.join("test_b.txt");
        copy_recursive(&file_a, &file_b).unwrap();
        assert!(file_b.exists());
        assert_eq!(fs::read_to_string(&file_b).unwrap(), "Hello PowerRanger");

        delete_entry(&file_a).unwrap();
        assert!(!file_a.exists());

        delete_entry(&temp_dir).unwrap();
        assert!(!temp_dir.exists());
    }
}
