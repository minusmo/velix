mod app;
mod clipboard;
mod config;
mod explorer;
mod picker;
mod theme;
mod ui;
mod updater;

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use crossterm::cursor::{Hide, SetCursorStyle, Show};
use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, Event, EventStream, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use futures::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use tokio::sync::mpsc;
use tokio::time::MissedTickBehavior;
use velix_lsp::LspEvent;
use velix_vim::Mode;

use crate::app::App;
use crate::clipboard::SystemClipboard;
use crate::updater::UpdateEvent;

/// How often open files are checked for changes made by other programs.
const DISK_POLL_INTERVAL: Duration = Duration::from_millis(500);

fn print_help() {
    println!(
        "velix {} — Vim modal editing powered by a Helix engine\n\n\
         USAGE:\n    velix [FILES_OR_DIRS...]\n\n\
         OPTIONS:\n    -h, --help         Show this help\n    -v, --version      Show version\n    --init-config      Create default ~/.config/velix/config.toml if missing\n    --check-update     Check GitHub Releases for a newer version\n    --update [--force] Check and install the latest release (prebuilt binary or cargo fallback)\n\n\
         HIGHLIGHTS:\n    \
         • Vim Verb→Motion grammar (dw, ci\", 3dd, ., registers, Visual/V-Line/V-Block, Ex :%s)\n    \
         • Helix Rope + Transactional Multi-Cursor engine (<C-n>, <A-j/k>, Visual s/S regex)\n    \
         • Tree-sitter highlighting & AST text objects (daf/cif, dac/cic, <A-o>/<A-i>, ]f/[f)\n    \
         • Built-in file explorer (<Space>e / :Ex), fuzzy picker (<Space>f/b///s/d), splits, & async LSP",
        env!("CARGO_PKG_VERSION")
    );
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut files = Vec::new();
    let mut do_update = false;
    let mut do_check_update = false;
    let mut force_update = false;

    for arg in &args {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            "-v" | "--version" => {
                println!("velix {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--init-config" => {
                let path = config::default_config_path().ok_or_else(|| {
                    anyhow::anyhow!(
                        "Could not determine config path (HOME/XDG_CONFIG_HOME is not set)"
                    )
                })?;
                if config::Config::ensure_default_file(&path)? {
                    println!("Created default config at {}", path.display());
                } else {
                    println!("Config already exists at {}", path.display());
                }
                return Ok(());
            }
            "--check-update" => {
                do_check_update = true;
            }
            "--update" => {
                do_update = true;
            }
            "--force" => {
                force_update = true;
            }
            _ => files.push(PathBuf::from(arg)),
        }
    }

    if do_update || do_check_update {
        let update_cfg = config::default_config_path()
            .and_then(|p| config::Config::load(&p).ok())
            .unwrap_or_default()
            .update;
        if do_update {
            return updater::run_cli_update(&update_cfg, force_update).await;
        }
        return updater::run_cli_check_update(&update_cfg).await;
    }

    let root_dir = std::env::current_dir()?;
    let (lsp_tx, mut lsp_rx) = mpsc::unbounded_channel::<LspEvent>();
    let (update_tx, mut update_rx) = mpsc::unbounded_channel::<UpdateEvent>();
    let mut app = App::new_with_config(root_dir, &files, lsp_tx, config::default_config_path())?;
    app.vim
        .registers
        .set_clipboard(Box::new(SystemClipboard::default()));
    app.set_update_sender(update_tx);
    app.spawn_startup_update_check();

    // Ensure terminal is ALWAYS restored even on panic
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            LeaveAlternateScreen,
            SetCursorStyle::DefaultUserShape,
            Show
        );
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableBracketedPaste, Hide)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_event_loop(&mut terminal, &mut app, &mut lsp_rx, &mut update_rx).await;

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        DisableBracketedPaste,
        LeaveAlternateScreen,
        SetCursorStyle::DefaultUserShape,
        Show
    )?;
    terminal.show_cursor()?;

    res
}

async fn run_event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    lsp_rx: &mut mpsc::UnboundedReceiver<LspEvent>,
    update_rx: &mut mpsc::UnboundedReceiver<UpdateEvent>,
) -> Result<()> {
    let mut events = EventStream::new();
    let mut last_mode = app.mode();
    let mut disk_poll = tokio::time::interval(DISK_POLL_INTERVAL);
    disk_poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut redraw = true;

    loop {
        if app.mode() != last_mode {
            last_mode = app.mode();
            let style = match last_mode {
                Mode::Insert => SetCursorStyle::SteadyBar,
                Mode::Replace => SetCursorStyle::SteadyUnderScore,
                _ => SetCursorStyle::SteadyBlock,
            };
            let _ = execute!(terminal.backend_mut(), style);
        }

        if redraw {
            terminal.draw(|frame| ui::draw(frame, app))?;
        }
        redraw = true;

        if app.should_quit {
            break;
        }

        tokio::select! {
            // In order, so that Ctrl-C reaches a macro that never ends.
            biased;
            maybe_ev = events.next() => {
                match maybe_ev {
                    Some(Ok(Event::Key(key))) if key.kind != KeyEventKind::Release => {
                        app.handle_crossterm_key(key);
                    }
                    Some(Ok(Event::Paste(text))) => app.handle_paste(&text),
                    Some(Ok(Event::Resize(_, _))) => {}
                    Some(Err(_)) | None => break,
                    _ => {}
                }
            }
            maybe_lsp = lsp_rx.recv() => {
                if let Some(ev) = maybe_lsp {
                    app.handle_lsp_event(ev);
                }
            }
            maybe_update = update_rx.recv() => {
                if let Some(ev) = maybe_update {
                    app.handle_update_event(ev);
                }
            }
            _ = disk_poll.tick() => {
                redraw = app.poll_disk();
            }
            _ = std::future::ready(()), if app.macro_running() => app.step_macro(),
        }
    }
    Ok(())
}
