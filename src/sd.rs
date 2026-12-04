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
    /// 2-character maker (publisher) code from the header, e.g. "01" for Nintendo.
    pub maker: Option<String>,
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
    let mut maker = None;
    if size >= 0x12 {
        if let Ok(mut f) = File::open(path) {
            if f.read_exact(&mut header).is_ok() {
                let c = &header[0x0C..0x10];
                if c.iter().all(|b| b.is_ascii_alphanumeric()) {
                    code = Some(String::from_utf8_lossy(c).to_uppercase());
                }
                let m = &header[0x10..0x12];
                if m.iter().all(|b| b.is_ascii_alphanumeric()) {
                    maker = Some(String::from_utf8_lossy(m).to_uppercase());
                }
                title = String::from_utf8_lossy(&header[..12])
                    .trim_end_matches('\0')
                    .trim()
                    .to_string();
            }
        }
    }
    Some(Rom { path: path.to_path_buf(), size, code, title, maker })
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

#[derive(Clone)]
pub struct PicoFile {
    pub label: String,
    pub size: Option<u64>,
    pub date: String,
}

#[derive(Clone)]
pub struct CardInfo {
    pub root: PathBuf,
    pub free: u64,
    pub total: u64,
    pub roms: Vec<Rom>,
    pub saves: Vec<PathBuf>,
    pub per_dir: Vec<(String, usize, u64)>,
    pub dups: Vec<(String, Vec<Rom>)>,
    pub no_code: Vec<Rom>,
    pub missing_covers: Vec<Rom>,
    pub pico_files: Vec<PicoFile>,
    pub themes: Vec<String>,
}

impl CardInfo {
    pub fn rom_size(&self) -> u64 {
        self.roms.iter().map(|r| r.size).sum()
    }
}

fn pico_file(p: &Path, label: &str) -> PicoFile {
    match std::fs::metadata(p) {
        Ok(m) => PicoFile {
            label: label.into(),
            size: Some(m.len()),
            date: m.modified().ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d").to_string()).unwrap_or_default(),
        },
        Err(_) => PicoFile { label: label.into(), size: None, date: String::new() },
    }
}

pub fn card_info(card: &Path) -> CardInfo {
    let roms = scan_roms(card, true);
    let saves = scan_saves(card);
    let pico = card.join("_pico");
    let mut pico_files = vec![pico_file(&card.join("_picoboot.nds"), "_picoboot.nds")];
    for f in ["picoLoader7.bin", "picoLoader9.bin", "aplist.bin", "savelist.bin", "patchlist.bin", "settings.json"] {
        pico_files.push(pico_file(&pico.join(f), &format!("_pico/{f}")));
    }
    let mut themes: Vec<String> = std::fs::read_dir(pico.join("themes"))
        .map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    themes.sort();

    let mut per: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for r in &roms {
        let d = r.path.parent().and_then(|p| p.strip_prefix(card).ok()).map(|p| p.display().to_string()).unwrap_or_default();
        let e = per.entry(if d.is_empty() { "(root)".into() } else { d }).or_default();
        e.0 += 1;
        e.1 += r.size;
    }
    let mut by_base: BTreeMap<String, Vec<Rom>> = BTreeMap::new();
    for r in &roms {
        if let Some(b) = r.base() {
            by_base.entry(b.to_string()).or_default().push(r.clone());
        }
    }
    CardInfo {
        free: free_space(card),
        total: total_space(card),
        per_dir: per.into_iter().map(|(d, (n, s))| (d, n, s)).collect(),
        dups: by_base.into_iter().filter(|(_, v)| v.len() > 1).collect(),
        no_code: roms.iter().filter(|r| r.code.is_none()).cloned().collect(),
        missing_covers: roms.iter().filter(|r| r.code.as_deref().map(|c| !cover_path(card, c).exists()).unwrap_or(false)).cloned().collect(),
        pico_files,
        themes,
        root: card.to_path_buf(),
        roms,
        saves,
    }
}

/// `picotools scan`
pub fn print_scan(card: &Path) -> Result<()> {
    let i = card_info(card);
    println!("Card: {}", card.display());
    println!("Space: {} free of {}", human(i.free), human(i.total));
    println!("\nPico Launcher files:");
    for f in &i.pico_files {
        match f.size {
            Some(sz) => println!("  {}: {} {}", f.label, human(sz), f.date),
            None => println!("  {}: MISSING", f.label),
        }
    }
    println!("  themes: {}", if i.themes.is_empty() { "-".into() } else { i.themes.join(", ") });
    println!("\nDS games: {} ({})", i.roms.len(), human(i.rom_size()));
    for (d, n, s) in &i.per_dir {
        println!("  {d}: {n} games, {}", human(*s));
    }
    if !i.dups.is_empty() {
        println!("\nSame game more than once (different name or region):");
        for (b, v) in &i.dups {
            println!("  [{b}] {}", v.iter().map(|r| format!("{} ({})", r.file_name(), r.code.as_deref().unwrap_or("?"))).collect::<Vec<_>>().join("  |  "));
        }
    }
    if !i.no_code.is_empty() {
        println!("\nNo valid game code (homebrew or damaged): {}", i.no_code.iter().map(|r| r.file_name()).collect::<Vec<_>>().join(", "));
    }
    let with_code = i.roms.len() - i.no_code.len();
    println!("\nCovers: {} of {} games have a cover", with_code - i.missing_covers.len(), with_code);
    if !i.missing_covers.is_empty() {
        let m = &i.missing_covers;
        println!("  missing: {}{}", m.iter().take(10).map(|r| r.file_name()).collect::<Vec<_>>().join(", "), if m.len() > 10 { format!(" ... (+{})", m.len() - 10) } else { String::new() });
    }
    println!("\nSave files: {}", i.saves.len());
    for s in i.saves.iter().take(20) {
        println!("  {}", s.strip_prefix(card).unwrap_or(s).display());
    }
    if i.saves.len() > 20 {
        println!("  ... (+{})", i.saves.len() - 20);
    }
    Ok(())
}
