use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use walkdir::WalkDir;

use crate::util::{free_space, human, total_space};

/// One Nintendo DS ROM found on disk.
#[derive(Debug, Clone)]
pub struct Rom {
    pub path: PathBuf,
    pub size: u64,
    /// 4-character game code from the header (e.g. "AZEE"), if valid.
    pub code: Option<String>,
    /// 12-character internal title from the header.
    pub title: String,
}

impl Rom {
    /// First 3 characters of the game code: the same for every region of a game.
    pub fn base(&self) -> Option<&str> {
        self.code.as_deref().map(|c| &c[..3])
    }
    pub fn region(&self) -> Option<char> {
        self.code.as_deref().and_then(|c| c.chars().nth(3))
    }
    pub fn file_name(&self) -> String {
        self.path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

pub fn is_nds(path: &Path) -> bool {
    path.extension().map(|e| e.eq_ignore_ascii_case("nds")).unwrap_or(false)
}

pub fn read_rom(path: &Path) -> Option<Rom> {
    let size = std::fs::metadata(path).ok()?.len();
    let mut header = [0u8; 0x12];
    let mut code = None;
    let mut title = String::new();
    if size >= 0x12 {
        if let Ok(mut f) = File::open(path) {
            if f.read_exact(&mut header).is_ok() {
                let c = &header[0x0C..0x10];
                if c.iter().all(|b| b.is_ascii_alphanumeric()) {
                    code = Some(String::from_utf8_lossy(c).to_uppercase());
                }
                title = String::from_utf8_lossy(&header[..12])
                    .trim_end_matches('\0')
                    .trim()
                    .to_string();
            }
        }
    }
    Some(Rom { path: path.to_path_buf(), size, code, title })
}

fn skip_dir(name: &str) -> bool {
    name.eq_ignore_ascii_case("System Volume Information")
        || name.eq_ignore_ascii_case("$RECYCLE.BIN")
        || name.eq_ignore_ascii_case("_pico")
        || name.starts_with('.')
}

/// All .nds files below `root` (not inside _pico or system folders).
/// With `recursive == false` only the folder itself is read.
pub fn scan_roms(root: &Path, recursive: bool) -> Vec<Rom> {
    let mut out = Vec::new();
    let walker = WalkDir::new(root).max_depth(if recursive { 16 } else { 1 });
    for e in walker
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_type().is_dir() || !skip_dir(&e.file_name().to_string_lossy()))
        .filter_map(|e| e.ok())
    {
        // Pico Launcher's own boot file is not a game
        if e.depth() == 1 && e.file_name().to_string_lossy().eq_ignore_ascii_case("_picoboot.nds") {
            continue;
        }
        if e.file_type().is_file() && is_nds(e.path()) {
            if let Some(r) = read_rom(e.path()) {
                out.push(r);
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Save files (.sav, .sav0-9, .sav2) anywhere on the card except system folders.
pub fn scan_saves(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| {
            let n = e.file_name().to_string_lossy();
            e.depth() == 0 || !e.file_type().is_dir() || !(n.eq_ignore_ascii_case("System Volume Information") || n.eq_ignore_ascii_case("$RECYCLE.BIN"))
        })
        .filter_map(|e| e.ok())
    {
        if !e.file_type().is_file() {
            continue;
        }
        let ext = e.path().extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext.starts_with("sav") && ext.len() <= 4 {
            out.push(e.path().to_path_buf());
        }
    }
    out.sort();
    out
}

pub fn is_pico_root(p: &Path) -> bool {
    p.join("_pico").is_dir()
}

/// Find mounted cards that contain a `_pico` folder.
pub fn detect_cards() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if cfg!(windows) {
        for l in b'A'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\", l as char));
            if is_pico_root(&p) {
                found.push(p);
            }
        }
    } else {
        for base in ["/media", "/run/media", "/Volumes", "/mnt"] {
            for e in WalkDir::new(base).min_depth(1).max_depth(2).into_iter().filter_map(|e| e.ok()) {
                if e.file_type().is_dir() && is_pico_root(e.path()) {
                    found.push(e.path().to_path_buf());
                }
            }
        }
    }
    found
}

/// Resolve the card root: explicit path, or the only detected card.
pub fn resolve_card(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        if !p.is_dir() {
            bail!("SD card path not found: {}", p.display());
        }
        if !is_pico_root(p) {
            eprintln!("warning: no _pico folder in {} (is this the card root?)", p.display());
        }
        return Ok(p.to_path_buf());
    }
    let cards = detect_cards();
    match cards.len() {
        0 => bail!("No SD card with a _pico folder found. Insert the card or pass --sd <path>."),
        1 => Ok(cards[0].clone()),
        _ => bail!(
            "Several Pico cards found ({}). Choose one with --sd <path>.",
            cards.iter().map(|c| c.display().to_string()).collect::<Vec<_>>().join(", ")
        ),
    }
}

pub fn cover_path(card: &Path, code: &str) -> PathBuf {
    card.join("_pico").join("covers").join("nds").join(format!("{code}.bmp"))
}

/// `picotools scan`
pub fn print_scan(card: &Path) -> Result<()> {
    let roms = scan_roms(card, true);
    let saves = scan_saves(card);
    let free = free_space(card);
    let total = total_space(card);
    println!("Card: {}", card.display());
    println!("Space: {} free of {}", human(free), human(total));

    // Pico files
    let pico = card.join("_pico");
    println!("\nPico Launcher files:");
    for f in ["_picoboot.nds"] {
        show_file(&card.join(f), f);
    }
    for f in ["picoLoader7.bin", "picoLoader9.bin", "aplist.bin", "savelist.bin", "patchlist.bin", "settings.json"] {
        show_file(&pico.join(f), &format!("_pico/{f}"));
    }
    let themes: Vec<String> = std::fs::read_dir(pico.join("themes"))
        .map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    println!("  themes: {}", if themes.is_empty() { "-".into() } else { themes.join(", ") });

    // ROMs per folder
    let mut per_dir: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for r in &roms {
        let d = r.path.parent().and_then(|p| p.strip_prefix(card).ok()).map(|p| p.display().to_string()).unwrap_or_default();
        let e = per_dir.entry(if d.is_empty() { "(root)".into() } else { d }).or_default();
        e.0 += 1;
        e.1 += r.size;
    }
    println!("\nDS games: {} ({})", roms.len(), human(roms.iter().map(|r| r.size).sum()));
    for (d, (n, s)) in &per_dir {
        println!("  {d}: {n} games, {}", human(*s));
    }

    // Same game in several versions / regions
    let mut by_base: BTreeMap<&str, Vec<&Rom>> = BTreeMap::new();
    for r in &roms {
        if let Some(b) = r.base() {
            by_base.entry(b).or_default().push(r);
        }
    }
    let dups: Vec<_> = by_base.iter().filter(|(_, v)| v.len() > 1).collect();
    if !dups.is_empty() {
        println!("\nSame game more than once (different name or region):");
        for (b, v) in dups {
            println!("  [{b}] {}", v.iter().map(|r| format!("{} ({})", r.file_name(), r.code.as_deref().unwrap_or("?"))).collect::<Vec<_>>().join("  |  "));
        }
    }
    let bad: Vec<_> = roms.iter().filter(|r| r.code.is_none()).collect();
    if !bad.is_empty() {
        println!("\nNo valid game code (homebrew or damaged): {}", bad.iter().map(|r| r.file_name()).collect::<Vec<_>>().join(", "));
    }

    // Covers
    let missing: Vec<_> = roms.iter().filter(|r| r.code.as_deref().map(|c| !cover_path(card, c).exists()).unwrap_or(false)).collect();
    println!("\nCovers: {} of {} games have a cover", roms.len() - missing.len() - bad.len(), roms.len() - bad.len());
    if !missing.is_empty() {
        println!("  missing: {}{}", missing.iter().take(10).map(|r| r.file_name()).collect::<Vec<_>>().join(", "), if missing.len() > 10 { format!(" ... (+{})", missing.len() - 10) } else { String::new() });
    }

    // Saves
    println!("\nSave files: {}", saves.len());
    for s in saves.iter().take(20) {
        println!("  {}", s.strip_prefix(card).unwrap_or(s).display());
    }
    if saves.len() > 20 {
        println!("  ... (+{})", saves.len() - 20);
    }
    Ok(())
}

fn show_file(p: &Path, label: &str) {
    match std::fs::metadata(p) {
        Ok(m) => {
            let date = m
                .modified()
                .ok()
                .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d").to_string())
                .unwrap_or_default();
            println!("  {label}: {} {date}", human(m.len()));
        }
        Err(_) => println!("  {label}: MISSING"),
    }
}
