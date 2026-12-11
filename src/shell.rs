use std::path::Path;
use std::process::Command;
use arboard::Clipboard;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub fn open_default(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let path_str = path.to_string_lossy();
        let status = Command::new("cmd")
            .args(["/c", "start", "", &path_str])
            .status()
            .map_err(|e| format!("Failed to launch file: {}", e))?;

        if status.success() {
            Ok(())
        } else {
            Err("Command returned non-zero status".to_string())
        }
    }

    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(path)
            .status()
            .map_err(|e| format!("Failed to open file: {}", e))?;
        Ok(())
    }
}

pub fn open_in_editor(path: &Path) -> Result<(), String> {
    let editor = std::env::var("EDITOR")
        .or_else(|_| std::env::var("VISUAL"))
        .unwrap_or_else(|_| {
            #[cfg(windows)]
            {
                // Check if code or notepad is available
                "notepad".to_string()
            }
            #[cfg(not(windows))]
            {
                "nano".to_string()
            }
        });

    Command::new(editor)
        .arg(path)
        .spawn()
        .map_err(|e| format!("Failed to start editor: {}", e))?;

    Ok(())
}

pub fn open_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let target = if path.is_file() {
            format!("/select,\"{}\"", path.to_string_lossy())
        } else {
            format!("\"{}\"", path.to_string_lossy())
        };

        Command::new("explorer")
            .raw_arg(target)
            .spawn()
            .map_err(|e| format!("Failed to launch explorer: {}", e))?;

        Ok(())
    }

    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to launch file manager: {}", e))?;
        Ok(())
    }
}

pub fn run_powershell_cmd(dir: &Path, command_str: &str) -> (bool, Vec<String>) {
    let output = Command::new("powershell")
        .current_dir(dir)
        .args(["-NoProfile", "-NonInteractive", "-Command", command_str])
        .output();

    match output {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let mut lines = Vec::new();

            for line in stdout.lines() {
                lines.push(line.to_string());
            }
            if !stderr.is_empty() {
                if !lines.is_empty() {
                    lines.push("--- STDERR ---".to_string());
                }
                for line in stderr.lines() {
                    lines.push(line.to_string());
                }
            }
            if lines.is_empty() {
                lines.push("<Command completed with no output>".to_string());
            }

            (out.status.success(), lines)
        }
        Err(e) => (false, vec![format!("Failed to execute command: {}", e)]),
    }
}

pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("Clipboard error: {}", e))?;
    clipboard.set_text(text).map_err(|e| format!("Failed to copy to clipboard: {}", e))?;
    Ok(())
}

pub fn open_windows_properties(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        // Use PowerShell comobject to invoke the native Windows Properties dialog
        let path_str = path.to_string_lossy();
        let script = format!(
            "$item = (New-Object -ComObject Shell.Application).NameSpace((Split-Path -Parent '{}')).ParseName((Split-Path -Leaf '{}')); $item.InvokeVerb('Properties')",
            path_str.replace("'", "''"),
            path_str.replace("'", "''")
        );

        Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .spawn()
            .map_err(|e| format!("Failed to open properties: {}", e))?;

        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err("Properties dialog is only supported on Windows".to_string())
    }
}
