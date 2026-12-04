//! Build the best game selection that fits on the card from a ranked list and a ROM archive.
//!
//! - A game is identified by the first 3 characters of its game code, so regional versions
//!   and renamed copies count as the same game.
//! - Games already on the card are never copied again.
//! - Games with a save file are always kept (unless `allow_removing_saved`).
//! - Only .nds files directly inside the target folder are ever removed; a removed game whose
//!   exact file (same code and size) is not in the archive is backed up first.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::sd::{scan_roms, Rom};
use crate::util::{clean_rom_name, confirm, free_space, human, Log, Progress};

#[derive(Clone)]
pub struct Options {
    pub card: PathBuf,
    pub target: PathBuf,
    pub archive: PathBuf,
    /// Ranked list of game codes; None uses the built-in Metacritic ranking.
    pub rank_file: Option<PathBuf>,
    pub keep: Vec<String>,
    pub margin: u64,
    pub backup_dir: PathBuf,
    /// Allow removing games that have a save file next to them (off by default).
    pub allow_removing_saved: bool,
}

#[derive(Clone, Default)]
pub struct Plan {
    pub kept: Vec<Rom>,
    pub copies: Vec<Rom>,
    pub remove: Vec<Rom>,
    pub need_backup: Vec<Rom>,
    pub protected: Vec<String>,
    pub forced_missing: Vec<String>,
    pub not_available: usize,
    pub archive_games: usize,
    pub free: u64,
    pub budget: u64,
    pub target_total: u64,
}

impl Plan {
    pub fn copy_size(&self) -> u64 {
        self.copies.iter().map(|r| r.size).sum()
    }
    pub fn remove_size(&self) -> u64 {
        self.remove.iter().map(|r| r.size).sum()
    }
    pub fn free_after(&self) -> u64 {
        (self.free + self.remove_size()).saturating_sub(self.copy_size())
    }
}

pub struct ApplyResult {
    pub added: usize,
    pub removed: usize,
    pub failed: Vec<String>,
}

/// True when a save file with the same name sits next to the ROM (Game.nds -> Game.sav, Game.sav1 ...).
pub fn has_save(rom: &Rom) -> bool {
    let (Some(dir), Some(stem)) = (rom.path.parent(), rom.path.file_stem()) else { return false };
    let stem = stem.to_string_lossy().to_lowercase();
    fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok()).any(|e| {
                let p = e.path();
                let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                ext.starts_with("sav") && p.file_stem().map(|s| s.to_string_lossy().to_lowercase() == stem).unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

/// Read a ranked list of game codes: either a CSV with a `code` column (optional `keep` column
/// with y/yes/1) or plain text with codes separated by whitespace. `#` starts a comment.
pub fn read_rank(path: &Path) -> Result<(Vec<String>, Vec<String>)> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).unwrap_or("");
    let mut codes = Vec::new();
    let mut keep = Vec::new();
    if first.to_lowercase().split(',').any(|h| h.trim() == "code") {
        let mut rdr = csv::ReaderBuilder::new().comment(Some(b'#')).flexible(true).from_reader(text.as_bytes());
        let headers = rdr.headers()?.clone();
        let ci = headers.iter().position(|h| h.trim().eq_ignore_ascii_case("code")).unwrap();
        let ki = headers.iter().position(|h| h.trim().eq_ignore_ascii_case("keep"));
        for rec in rdr.records() {
            let rec = rec?;
            let Some(c) = rec.get(ci).map(|s| s.trim().to_uppercase()) else { continue };
            if c.len() < 3 {
                continue;
            }
            if let Some(k) = ki.and_then(|k| rec.get(k)) {
                if matches!(k.trim().to_lowercase().as_str(), "y" | "yes" | "1" | "true" | "x") {
                    keep.push(c[..3].to_string());
                }
            }
            codes.push(c[..3].to_string());
        }
    } else {
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("");
            for t in line.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
                let t = t.trim().to_uppercase();
                if t.len() >= 3 && t.chars().all(|c| c.is_ascii_alphanumeric()) {
                    codes.push(t[..3].to_string());
                }
            }
        }
    }
    Ok((codes, keep))
}

fn region_rank(r: &Rom) -> u8 {
    match r.region() {
        Some('E') => 0,
        Some('P') | Some('O') => 1,
        Some('J') => 9,
        _ => 5,
    }
}

/// Best archive copy for each game: English region first, then the smallest file.
pub fn index_archive(all: &[Rom]) -> HashMap<String, Rom> {
    let mut best: HashMap<String, Rom> = HashMap::new();
    for r in all {
        if r.size < 0x200 {
            continue;
        }
        let Some(b) = r.base().map(str::to_string) else { continue };
        let better = match best.get(&b) {
            None => true,
            Some(cur) => (region_rank(r), r.size) < (region_rank(cur), cur.size),
        };
        if better {
            best.insert(b, r.clone());
        }
    }
    best
}

fn in_folder(r: &Rom, folder: &Path) -> bool {
    r.path.parent().and_then(|p| fs::canonicalize(p).ok()).map(|p| p == folder).unwrap_or(false)
}

pub fn plan(o: &Options, log: Log) -> Result<Plan> {
    if !o.target.is_dir() {
        bail!("Games folder not found: {}", o.target.display());
    }
    if !o.archive.is_dir() {
        bail!("Archive folder not found: {}", o.archive.display());
    }
    let (rank, file_keep) = match &o.rank_file {
        Some(f) => read_rank(f)?,
        None => (crate::games::builtin_rank(), Vec::new()),
    };
    let mut forced: Vec<String> = o.keep.iter().map(|k| k.trim().to_uppercase()).filter(|k| k.len() >= 3).map(|k| k[..3].to_string()).collect();
    forced.extend(file_keep);

    log("Reading card...".into());
    let target_canon = fs::canonicalize(&o.target)?;
    let card_roms = scan_roms(&o.card, true);
    let target_roms: Vec<Rom> = card_roms.iter().filter(|r| in_folder(r, &target_canon)).cloned().collect();
    let mut on_card: HashMap<String, Vec<(Rom, bool)>> = HashMap::new();
    for r in &card_roms {
        if let Some(b) = r.base() {
            on_card.entry(b.to_string()).or_default().push((r.clone(), in_folder(r, &target_canon)));
        }
    }
    let mut p = Plan { target_total: target_roms.iter().map(|r| r.size).sum(), free: free_space(&o.card), ..Default::default() };
    p.budget = (p.free + p.target_total).saturating_sub(o.margin);

    // games being played (they have a save) go first
    let mut saved_first = Vec::new();
    if !o.allow_removing_saved {
        for r in target_roms.iter().filter(|r| has_save(r)) {
            p.protected.push(r.file_name());
            if let Some(b) = r.base() {
                saved_first.push(b.to_string());
            }
        }
    }
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    for c in saved_first.iter().chain(forced.iter()).chain(rank.iter()) {
        if seen.insert(c.clone()) {
            order.push(c.clone());
        }
    }
    let must: HashSet<String> = saved_first.into_iter().chain(forced).collect();

    log(format!("Reading archive {} ...", o.archive.display()));
    let archive_all = scan_roms(&o.archive, true);
    let archive = index_archive(&archive_all);
    p.archive_games = archive.len();

    let mut used = 0u64;
    for code in &order {
        if let Some(copies) = on_card.get(code) {
            let mut c = copies.clone();
            c.sort_by_key(|(r, t)| (!has_save(r), *t, region_rank(r)));
            let (rom, in_target) = c[0].clone();
            let cost = if in_target { rom.size } else { 0 };
            if used + cost <= p.budget || must.contains(code) {
                used += cost;
                p.kept.push(rom);
            }
        } else if let Some(rom) = archive.get(code) {
            if used + rom.size <= p.budget {
                used += rom.size;
                p.copies.push(rom.clone());
            } else if must.contains(code) {
                p.forced_missing.push(code.clone());
            }
        } else {
            p.not_available += 1;
        }
    }

    let keep_paths: HashSet<PathBuf> = p.kept.iter().map(|r| r.path.clone()).collect();
    p.remove = target_roms.into_iter().filter(|r| !keep_paths.contains(&r.path)).collect();
    let archive_has: HashSet<(String, u64)> = archive_all.into_iter().filter_map(|r| r.code.map(|c| (c, r.size))).collect();
    p.need_backup = p.remove.iter().filter(|r| r.code.as_ref().map(|c| !archive_has.contains(&(c.clone(), r.size))).unwrap_or(true)).cloned().collect();
    log(format!(
        "Plan: keep {}, add {} ({}), remove {} ({}), back up {}",
        p.kept.len(),
        p.copies.len(),
        human(p.copy_size()),
        p.remove.len(),
        human(p.remove_size()),
        p.need_backup.len()
    ));
    Ok(p)
}

pub fn apply(o: &Options, p: &Plan, log: Log, progress: Progress) -> Result<ApplyResult> {
    let target_canon = fs::canonicalize(&o.target)?;
    let steps = p.need_backup.len() + p.remove.len() + p.copies.len();
    let mut step = 0;
    progress(0, steps);

    // 1. backup
    if !p.need_backup.is_empty() {
        fs::create_dir_all(&o.backup_dir)?;
        for r in &p.need_backup {
            let dst = o.backup_dir.join(r.file_name());
            fs::copy(&r.path, &dst).with_context(|| format!("backing up {}", r.path.display()))?;
            if fs::metadata(&dst)?.len() != r.size {
                bail!("backup of {} could not be verified; nothing was removed", r.file_name());
            }
            log(format!("  backed up {}", r.file_name()));
            step += 1;
            progress(step, steps);
        }
    }
    // 2. remove (only .nds directly in the target folder)
    let mut res = ApplyResult { added: 0, removed: 0, failed: Vec::new() };
    for r in &p.remove {
        if in_folder(r, &target_canon) && crate::sd::is_nds(&r.path) {
            fs::remove_file(&r.path).with_context(|| format!("removing {}", r.path.display()))?;
            log(format!("  removed {}", r.file_name()));
            res.removed += 1;
        }
        step += 1;
        progress(step, steps);
    }
    // 3. copy
    for r in &p.copies {
        let base = clean_rom_name(&r.file_name());
        let mut name = base.clone();
        let mut dst = o.target.join(&name);
        let mut n = 2;
        while dst.exists() {
            name = format!("{} ({n}).nds", base.trim_end_matches(".nds"));
            dst = o.target.join(&name);
            n += 1;
        }
        if free_space(&o.card) < r.size + 16 * 1024 * 1024 {
            log(format!("Card is full, stopped before {name}"));
            break;
        }
        let tmp = dst.with_extension("nds.part");
        let ok = fs::copy(&r.path, &tmp).and_then(|_| fs::rename(&tmp, &dst)).is_ok() && fs::metadata(&dst).map(|m| m.len()).unwrap_or(0) == r.size;
        if ok {
            log(format!("  added {name}"));
            res.added += 1;
        } else {
            let _ = fs::remove_file(&tmp);
            let _ = fs::remove_file(&dst);
            log(format!("  FAILED {name}"));
            res.failed.push(name);
        }
        step += 1;
        progress(step, steps);
    }
    log(format!("Done. Already on card: {} | added: {} | removed: {} | free space: {}", p.kept.len(), res.added, res.removed, human(free_space(&o.card))));
    Ok(res)
}

/// CLI: print the plan, then apply when asked.
pub fn run_cli(o: &Options, do_apply: bool, yes: bool) -> Result<()> {
    let log = |s: String| println!("{s}");
    let p = plan(o, &log)?;
    println!("Free space: {}   games in target folder: {}   budget: {}", human(p.free), human(p.target_total), human(p.budget));
    if !p.protected.is_empty() {
        println!("Protected because they have a save file: {}", p.protected.join(", "));
    }
    println!("\n== Plan ==");
    println!("Already on the card and kept: {}", p.kept.len());
    println!("To copy from the archive:     {} ({})", p.copies.len(), human(p.copy_size()));
    println!("To remove from {}: {} ({})", o.target.display(), p.remove.len(), human(p.remove_size()));
    println!("Backed up before removal:     {}", p.need_backup.len());
    println!("Expected free space after:    {}", human(p.free_after()));
    if !p.forced_missing.is_empty() {
        println!("WARNING: forced games that do not fit: {}", p.forced_missing.join(", "));
    }
    if p.not_available > 0 {
        println!("Not in the archive (skipped): {}", p.not_available);
    }
    println!("\n-- copy --");
    for r in &p.copies {
        println!("  + {}  [{} {}]", clean_rom_name(&r.file_name()), r.code.as_deref().unwrap_or("?"), r.title);
    }
    println!("-- remove --");
    for r in &p.remove {
        println!("  - {}", r.file_name());
    }
    for r in &p.need_backup {
        println!("  * backup first: {}", r.file_name());
    }
    if !do_apply {
        println!("\nPreview only, nothing was changed. Run again with --apply to do it.");
        return Ok(());
    }
    if !yes && !confirm("\nApply these changes to the card?") {
        println!("Cancelled.");
        return Ok(());
    }
    let prog = |_d: usize, _t: usize| {};
    apply(o, &p, &log, &prog).map(|_| ())
}
