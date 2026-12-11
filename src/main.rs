mod app;
mod fs_utils;
mod preview;
mod shell;
mod types;
mod ui;

use std::env;
use std::io::stdout;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use crossterm::{
    cursor::Show,
    event::{self, DisableMouseCapture, EnableMouseCapture, Event},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};

use app::App;

fn print_help() {
    println!(
        r#"PowerRanger - Terminal File Explorer for PowerShell (Ranger clone in Rust)

USAGE:
    powerranger [OPTIONS] [PATH]

ARGS:
    <PATH>    Initial directory to open (defaults to current directory)

OPTIONS:
    --choosedir <FILE>    Write the last visited directory to <FILE> on exit
    -h, --help            Print this help message
    -v, --version         Print version information
"#
    );
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = env::args().collect();
    let mut initial_path = None;
    let mut choosedir = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            "-v" | "--version" => {
                println!("PowerRanger v{}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--choosedir" => {
                if i + 1 < args.len() {
                    choosedir = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
            }
            arg if !arg.starts_with('-') && initial_path.is_none() => {
                initial_path = Some(PathBuf::from(arg));
            }
            _ => {}
        }
        i += 1;
    }

    // Set panic hook to ensure terminal is restored if panic occurs
    let default_panic = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), DisableMouseCapture, LeaveAlternateScreen, Show);
        default_panic(info);
    }));

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(initial_path, choosedir);

    // Event loop
    while !app.should_quit {
        terminal.draw(|f| ui::draw(f, &app))?;

        if app.spawn_shell_requested {
            app.spawn_shell_requested = false;

            // Temporarily restore terminal for interactive shell
            disable_raw_mode()?;
            execute!(terminal.backend_mut(), DisableMouseCapture, LeaveAlternateScreen, Show)?;

            println!("\x1b[1;36mPowerRanger:\x1b[0m Spawning PowerShell in \x1b[1m{}\x1b[0m", app.current_dir.display());
            println!("Type \x1b[1;33mexit\x1b[0m to return to PowerRanger.\n");

            let _ = Command::new("powershell")
                .current_dir(&app.current_dir)
                .args(["-NoLogo"])
                .status();

            // Re-initialize terminal
            enable_raw_mode()?;
            execute!(terminal.backend_mut(), EnterAlternateScreen, EnableMouseCapture)?;
            terminal.clear()?;
            app.reload_all();
            continue;
        }

        app.tick();

        if event::poll(Duration::from_millis(16))? {
            let size = terminal.size()?;
            while event::poll(Duration::from_millis(0))? {
                match event::read()? {
                    Event::Key(key) => {
                        app.handle_key(key);
                    }
                    Event::Mouse(mouse) => {
                        app.handle_mouse(mouse, size.width, size.height);
                    }
                    _ => {}
                }
            }
        }
    }

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), DisableMouseCapture, LeaveAlternateScreen, Show)?;
    terminal.show_cursor()?;

    Ok(())
}
