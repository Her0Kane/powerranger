use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use crate::fs_utils::{format_size, get_file_attributes_windows, get_icon_and_color};
use crate::types::{FileEntry, PreviewContent};

const MAX_PREVIEW_LINES: usize = 200;
const MAX_PREVIEW_BYTES: usize = 128 * 1024; // 128 KB
const MAX_HEX_BYTES: usize = 512;

pub fn generate_preview(entry: Option<&FileEntry>) -> PreviewContent {
    let entry = match entry {
        Some(e) => e,
        None => return PreviewContent::Empty,
    };

    if entry.is_dir {
        return preview_directory(&entry.path);
    }

    let ext_lower = entry.extension.to_lowercase();

    // Check for zip archives
    if ext_lower == "zip" {
        if let Ok(zip_preview) = preview_zip(&entry.path) {
            return zip_preview;
        }
    }

    // Check for media files
    if matches!(
        ext_lower.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "mp4" | "mkv" | "mp3" | "wav" | "flac" | "pdf"
    ) {
        return preview_media(entry);
    }

    // Check if binary or text
    preview_file(&entry.path, entry.size, &ext_lower)
}

fn preview_directory(path: &Path) -> PreviewContent {
    let mut items = Vec::new();
    let mut total_count = 0;

    if let Ok(read_dir) = fs::read_dir(path) {
        for entry in read_dir.flatten() {
            total_count += 1;
            if items.len() < 50 {
                let name = entry.file_name().to_string_lossy().to_string();
                let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                let ext = entry.path().extension().and_then(|s| s.to_str()).unwrap_or("").to_string();
                let (icon, _) = get_icon_and_color(&name, is_dir, &ext);
                items.push((name, icon, is_dir));
            }
        }
    } else {
        return PreviewContent::Error("Permission Denied / Unreadable Directory".to_string());
    }

    items.sort_by(|a, b| {
        if a.2 != b.2 {
            b.2.cmp(&a.2)
        } else {
            a.0.to_lowercase().cmp(&b.0.to_lowercase())
        }
    });

    PreviewContent::Directory { items, total_count }
}

fn preview_zip(path: &Path) -> Result<PreviewContent, ()> {
    let file = File::open(path).map_err(|_| ())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| ())?;

    let total_count = archive.len();
    let mut items = Vec::new();

    let display_count = total_count.min(60);
    for i in 0..display_count {
        if let Ok(file) = archive.by_index(i) {
            let name = file.name().to_string();
            let size = format_size(file.size());
            let is_dir = file.is_dir();
            let prefix = if is_dir { "📁 " } else { "📄 " };
            items.push(format!("{}{} ({})", prefix, name, size));
        }
    }

    Ok(PreviewContent::Zip { items, total_count })
}

fn preview_media(entry: &FileEntry) -> PreviewContent {
    let (readonly, hidden, system, archive) = get_file_attributes_windows(&entry.path);
    let mut details = Vec::new();

    details.push(("Type".to_string(), format!("{} Media/Document", entry.extension.to_uppercase())));
    details.push(("Size".to_string(), format_size(entry.size)));
    if let Some(mod_time) = entry.modified {
        details.push(("Modified".to_string(), mod_time.format("%Y-%m-%d %H:%M:%S").to_string()));
    }
    details.push((
        "Attributes".to_string(),
        format!(
            "{}{}{}{}",
            if readonly { "R" } else { "-" },
            if hidden { "H" } else { "-" },
            if system { "S" } else { "-" },
            if archive { "A" } else { "-" }
        ),
    ));

    // Try reading basic dimensions for common image formats (PNG/JPEG)
    if entry.extension.eq_ignore_ascii_case("png") {
        if let Ok(file) = File::open(&entry.path) {
            let mut reader = BufReader::new(file);
            let mut header = [0u8; 24];
            if reader.read_exact(&mut header).is_ok() && &header[1..4] == b"PNG" {
                let width = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
                let height = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
                details.push(("Dimensions".to_string(), format!("{} × {} px", width, height)));
            }
        }
    }

    details.push(("Path".to_string(), entry.path.to_string_lossy().to_string()));

    PreviewContent::MediaInfo {
        title: entry.name.clone(),
        details,
    }
}

fn preview_file(path: &Path, file_size: u64, ext: &str) -> PreviewContent {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) => return PreviewContent::Error(format!("Cannot open file: {}", e)),
    };

    let mut reader = BufReader::new(file);
    let mut initial_buffer = vec![0u8; 1024];
    let bytes_read = match reader.read(&mut initial_buffer) {
        Ok(b) => b,
        Err(e) => return PreviewContent::Error(format!("Read error: {}", e)),
    };

    if bytes_read == 0 {
        return PreviewContent::Text {
            lines: vec!["<Empty File>".to_string()],
            total_lines: 0,
            detected_lang: get_language_name(ext).to_string(),
        };
    }

    // Check if content appears to be binary (contains null bytes)
    let is_binary = initial_buffer[..bytes_read].contains(&0);

    if is_binary {
        return generate_hex_dump(path, file_size);
    }

    // Rewind or re-open for text line reading
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) => return PreviewContent::Error(format!("Cannot read text: {}", e)),
    };
    let reader = BufReader::new(file);

    let mut lines = Vec::new();
    let mut total_lines = 0;
    let mut total_bytes = 0;

    for line_res in reader.lines() {
        total_lines += 1;
        match line_res {
            Ok(line) => {
                total_bytes += line.len();
                if lines.len() < MAX_PREVIEW_LINES && total_bytes < MAX_PREVIEW_BYTES {
                    lines.push(line);
                }
            }
            Err(_) => {
                // If decoding fails partway, switch to hex
                return generate_hex_dump(path, file_size);
            }
        }
    }

    PreviewContent::Text {
        lines,
        total_lines,
        detected_lang: get_language_name(ext).to_string(),
    }
}

fn generate_hex_dump(path: &Path, size: u64) -> PreviewContent {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(e) => return PreviewContent::Error(format!("Cannot read binary: {}", e)),
    };

    let mut buffer = vec![0u8; MAX_HEX_BYTES];
    let bytes_read = file.read(&mut buffer).unwrap_or(0);

    let mut lines = Vec::new();
    for (i, chunk) in buffer[..bytes_read].chunks(16).enumerate() {
        let offset = i * 16;
        let mut hex_part = String::new();
        let mut ascii_part = String::new();

        for (j, &byte) in chunk.iter().enumerate() {
            if j == 8 {
                hex_part.push(' ');
            }
            hex_part.push_str(&format!("{:02X} ", byte));

            if byte >= 32 && byte <= 126 {
                ascii_part.push(byte as char);
            } else {
                ascii_part.push('.');
            }
        }

        // Pad hex part if chunk is less than 16 bytes
        let remaining = 16 - chunk.len();
        if remaining > 0 {
            for j in 0..remaining {
                if chunk.len() + j == 8 {
                    hex_part.push(' ');
                }
                hex_part.push_str("   ");
            }
        }

        lines.push(format!("{:08X}  {:<49} |{}|", offset, hex_part, ascii_part));
    }

    if size > bytes_read as u64 {
        lines.push(format!("... (total size: {})", format_size(size)));
    }

    PreviewContent::Hex { lines, size }
}

fn get_language_name(ext: &str) -> &'static str {
    match ext {
        "rs" => "Rust",
        "ps1" | "psm1" | "psd1" => "PowerShell",
        "py" | "pyw" => "Python",
        "js" | "mjs" => "JavaScript",
        "ts" | "tsx" => "TypeScript",
        "json" => "JSON",
        "toml" => "TOML",
        "yaml" | "yml" => "YAML",
        "md" => "Markdown",
        "html" | "htm" => "HTML",
        "css" | "scss" => "CSS",
        "c" | "h" => "C",
        "cpp" | "hpp" => "C++",
        "cs" => "C#",
        "go" => "Go",
        "java" => "Java",
        "xml" => "XML",
        "sh" | "bash" => "Shell Script",
        "bat" | "cmd" => "Batch File",
        "sql" => "SQL",
        _ => "Plain Text",
    }
}
