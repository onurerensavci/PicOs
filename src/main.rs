mod covers;
mod saves;
mod sd;
mod select;
mod util;

use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};

use util::prompt;

#[derive(Parser)]
#[command(name = "picotools", version, about = "SD card toolbox for Pico Launcher (Nintendo DS flashcarts)")]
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

#[derive(Serialize, Deserialize, Default)]
struct Config {
    sd: Option<PathBuf>,
    archive: Option<PathBuf>,
    rank: Option<PathBuf>,
    target: Option<PathBuf>,
    backup_dir: Option<PathBuf>,
    keep: Vec<String>,
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

fn data_dir() -> PathBuf {
    home().join("Documents").join("PicoTools")
}

fn config_path() -> PathBuf {
    data_dir().join("picotools.json")
}

fn load_config() -> Config {
    std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_config(c: &Config) {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(config_path(), serde_json::to_string_pretty(c).unwrap_or_default());
}

fn default_backup_dir(cfg: &Config) -> PathBuf {
    cfg.backup_dir.clone().unwrap_or_else(|| data_dir().join("SaveBackups"))
}

fn default_target(card: &Path) -> PathBuf {
    for c in ["ROMs/DS", "Games", "roms/nds", "NDS"] {
        let p = card.join(c);
        if p.is_dir() {
            return p;
        }
    }
    card.to_path_buf()
}

fn main() {
    let cli = Cli::parse();
    let interactive = cli.cmd.is_none();
    let res = match cli.cmd {
        None => menu(cli.sd),
        Some(cmd) => run(cmd, cli.sd),
    };
    if let Err(e) = res {
        eprintln!("Error: {e:#}");
        if interactive {
            prompt("Press Enter to exit...");
        }
        std::process::exit(1);
    }
}

fn run(cmd: Cmd, sd: Option<PathBuf>) -> Result<()> {
    let cfg = load_config();
    let card = || sd::resolve_card(sd.as_deref().or(cfg.sd.as_deref()));
    match cmd {
        Cmd::Scan => sd::print_scan(&card()?),
        Cmd::Saves { action: SavesCmd::Backup { to, keep } } => {
            saves::backup(&card()?, &to.unwrap_or_else(|| default_backup_dir(&cfg)), keep).map(|_| ())
        }
        Cmd::Saves { action: SavesCmd::List { to } } => {
            saves::print_list(&to.unwrap_or_else(|| default_backup_dir(&cfg)));
            Ok(())
        }
        Cmd::Covers { overwrite, threads } => covers::run(&card()?, overwrite, threads).map(|_| ()),
        Cmd::Select { archive, rank, target, keep, margin_mb, backup_dir, apply, yes, allow_removing_saved } => {
            let card = card()?;
            let target = target.unwrap_or_else(|| default_target(&card));
            select::run(&select::Options {
                target,
                archive,
                rank_file: rank,
                keep,
                margin: margin_mb * 1024 * 1024,
                backup_dir: backup_dir.unwrap_or_else(|| data_dir().join("RemovedGames")),
                apply,
                yes,
                allow_removing_saved,
                card,
            })
        }
    }
}

fn ask_path(label: &str, current: &Option<PathBuf>) -> Option<PathBuf> {
    let cur = current.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    let s = prompt(&format!("{label} [{cur}]: "));
    let s = s.trim_matches('"');
    if s.is_empty() {
        current.clone()
    } else {
        Some(PathBuf::from(s))
    }
}

fn menu(sd_arg: Option<PathBuf>) -> Result<()> {
    let mut cfg = load_config();
    println!("PicoTools {} - SD card toolbox for Pico Launcher", env!("CARGO_PKG_VERSION"));
    loop {
        let card = sd::resolve_card(sd_arg.as_deref().or(cfg.sd.as_deref()));
        match &card {
            Ok(c) => println!("\nCard: {}  ({} free)", c.display(), util::human(util::free_space(c))),
            Err(e) => println!("\nCard: not found ({e})"),
        }
        println!("  1) Scan card");
        println!("  2) Back up saves  -> {}", default_backup_dir(&cfg).display());
        println!("  3) Download missing covers");
        println!("  4) Game selection (preview, then apply)");
        println!("  5) Settings");
        println!("  0) Exit");
        let choice = prompt("> ");
        let r: Result<()> = (|| {
            match choice.as_str() {
                "1" => sd::print_scan(card.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?),
                "2" => saves::backup(card.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?, &default_backup_dir(&cfg), 30).map(|_| ()),
                "3" => covers::run(card.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?, false, 4).map(|_| ()),
                "4" => {
                    let c = card.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?.clone();
                    if cfg.archive.is_none() {
                        cfg.archive = ask_path("ROM archive folder", &cfg.archive);
                    }
                    if cfg.rank.is_none() {
                        cfg.rank = ask_path("Ranked list file (CSV or text)", &cfg.rank);
                    }
                    save_config(&cfg);
                    let (Some(archive), Some(rank)) = (cfg.archive.clone(), cfg.rank.clone()) else {
                        anyhow::bail!("archive folder and ranked list are needed");
                    };
                    let mut o = select::Options {
                        target: cfg.target.clone().unwrap_or_else(|| default_target(&c)),
                        archive,
                        rank_file: rank,
                        keep: cfg.keep.clone(),
                        margin: 200 * 1024 * 1024,
                        backup_dir: data_dir().join("RemovedGames"),
                        apply: false,
                        yes: false,
                        allow_removing_saved: false,
                        card: c,
                    };
                    select::run(&o)?;
                    if util::confirm("\nApply this plan now?") {
                        o.apply = true;
                        o.yes = true;
                        select::run(&o)?;
                    }
                    Ok(())
                }
                "5" => {
                    cfg.sd = ask_path("Card root (empty = auto-detect)", &cfg.sd);
                    cfg.archive = ask_path("ROM archive folder", &cfg.archive);
                    cfg.rank = ask_path("Ranked list file", &cfg.rank);
                    cfg.target = ask_path("Games folder on the card", &cfg.target);
                    cfg.backup_dir = ask_path("Save backup folder", &cfg.backup_dir);
                    let k = prompt(&format!("Always keep these game codes, comma separated [{}]: ", cfg.keep.join(",")));
                    if !k.is_empty() {
                        cfg.keep = k.split(',').map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty()).collect();
                    }
                    save_config(&cfg);
                    println!("Saved to {}", config_path().display());
                    Ok(())
                }
                "0" | "q" => std::process::exit(0),
                _ => Ok(()),
            }
        })();
        if let Err(e) = r {
            println!("Error: {e:#}");
        }
    }
}
