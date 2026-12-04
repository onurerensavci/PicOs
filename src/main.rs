// No console window when the GUI is started by double-click on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod config;
mod covers;
mod gui;
mod saves;
mod sd;
mod select;
mod util;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use config::{data_dir, default_target, Config};

#[derive(Parser)]
#[command(name = "picotools", version, about = "SD card toolbox for Pico Launcher (Nintendo DS flashcarts). Run without a command for the window.")]
struct Cli {
    /// Card root (the folder that holds _pico). Detected automatically when omitted.
    #[arg(long, global = true)]
    sd: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show free space, games, duplicates, missing covers and save files
    Scan,
    /// Back up or list save files
    Saves {
        #[command(subcommand)]
        action: SavesCmd,
    },
    /// Download missing covers from GameTDB into _pico/covers/nds
    Covers {
        /// Replace covers that already exist
        #[arg(long)]
        overwrite: bool,
        #[arg(long, default_value_t = 4)]
        threads: usize,
    },
    /// Fill the card with the best games from an archive, following a ranked list
    Select {
        /// Folder with your ROM archive (searched recursively)
        #[arg(long)]
        archive: PathBuf,
        /// Ranked list of game codes (CSV with a `code` column, or plain text)
        #[arg(long)]
        rank: PathBuf,
        /// Folder on the card that holds the games (default: <card>/ROMs/DS, else <card>/Games)
        #[arg(long)]
        target: Option<PathBuf>,
        /// Game codes that must stay / be added whatever their rank (e.g. IPK for HeartGold)
        #[arg(long, value_delimiter = ',')]
        keep: Vec<String>,
        /// Space to leave free on the card, in MB
        #[arg(long, default_value_t = 200)]
        margin_mb: u64,
        /// Where removed games without an archive copy are backed up
        #[arg(long)]
        backup_dir: Option<PathBuf>,
        /// Actually change the card (default: preview only)
        #[arg(long)]
        apply: bool,
        /// Do not ask for confirmation
        #[arg(long)]
        yes: bool,
        /// Also remove games that have a save file (by default they are always kept)
        #[arg(long)]
        allow_removing_saved: bool,
    },
}

#[derive(Subcommand)]
enum SavesCmd {
    /// Copy all save files into a dated backup folder
    Backup {
        /// Backup folder (default: Documents/PicoTools/SaveBackups). Point it at a OneDrive/Google Drive folder for cloud copies.
        #[arg(long)]
        to: Option<PathBuf>,
        /// Number of backups to keep (0 = keep all)
        #[arg(long, default_value_t = 30)]
        keep: usize,
    },
    /// List existing backups
    List {
        #[arg(long)]
        to: Option<PathBuf>,
    },
}

#[cfg(windows)]
fn attach_console() {
    // The exe is a GUI app; reuse the terminal it was started from for CLI output.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    if std::env::args_os().len() <= 1 {
        if let Err(e) = gui::run() {
            eprintln!("Could not open the window: {e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(windows)]
    attach_console();
    let cli = Cli::parse();
    let Some(cmd) = cli.cmd else {
        let _ = gui::run();
        return;
    };
    if let Err(e) = run(cmd, cli.sd) {
        eprintln!("Error: {e:#}");
        std::process::exit(1);
    }
}

fn run(cmd: Cmd, sd: Option<PathBuf>) -> Result<()> {
    let cfg = Config::load();
    let card = || sd::resolve_card(sd.as_deref().or(cfg.sd.as_deref()));
    let log = |s: String| println!("{s}");
    match cmd {
        Cmd::Scan => sd::print_scan(&card()?),
        Cmd::Saves { action: SavesCmd::Backup { to, keep } } => saves::backup(&card()?, &to.unwrap_or_else(|| cfg.backup_dir()), keep, &log).map(|_| ()),
        Cmd::Saves { action: SavesCmd::List { to } } => {
            saves::print_list(&to.unwrap_or_else(|| cfg.backup_dir()));
            Ok(())
        }
        Cmd::Covers { overwrite, threads } => covers::run(&card()?, overwrite, threads, &log, &|_, _| {}).map(|_| ()),
        Cmd::Select { archive, rank, target, keep, margin_mb, backup_dir, apply, yes, allow_removing_saved } => {
            let card = card()?;
            let o = select::Options {
                target: target.unwrap_or_else(|| default_target(&card)),
                archive,
                rank_file: rank,
                keep,
                margin: margin_mb * 1024 * 1024,
                backup_dir: backup_dir.unwrap_or_else(|| data_dir().join("RemovedGames")),
                allow_removing_saved,
                card,
            };
            select::run_cli(&o, apply, yes)
        }
    }
}
