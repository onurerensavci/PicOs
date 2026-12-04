//! Build the best game selection that fits on the card from a ranked list and a ROM archive.
//!
//! - A game is identified by the first 3 characters of its game code, so regional versions
//!   and renamed copies count as the same game.
//! - Games already on the card are never copied again.
//! - Only .nds files directly inside the target folder are ever removed; a removed game whose
//!   exact file (same code and size) is not in the archive is backed up first.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::sd::{scan_roms, Rom};
use crate::util::{clean_rom_name, confirm, free_space, human};

pub struct Options {
    pub card: PathBuf,
    pub target: PathBuf,
    pub archive: PathBuf,
    pub rank_file: PathBuf,
    pub keep: Vec<String>,
    pub margin: u64,
    pub backup_dir: PathBuf,
    pub apply: bool,
    pub yes: bool,
    /// Allow removing games that have a save file next to them (off by default).
    pub allow_removing_saved: bool,
}

/// True when a save file with the same name sits next to the ROM (Game.nds -> Game.sav, Game.sav1 ...).
fn has_save(rom: &Rom) -> bool {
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
/// with y/yes/1) or plain text with codes separated by whitespace. Lines starting with # are ignored.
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
        Some('E') => 0,           // USA
        Some('P') | Some('O') => 1, // Europe / international
        Some('J') => 9,           // Japanese text
        _ => 5,
    }
}

/// Best archive copy for each game: English region first, then the smallest file.
pub fn index_archive(archive: &Path) -> HashMap<String, Rom> {
    let mut best: HashMap<String, Rom> = HashMap::new();
    for r in scan_roms(archive, true) {
        if r.size < 0x200 {
            continue;
        }
        let Some(b) = r.base().map(str::to_string) else { continue };
        let better = match best.get(&b) {
            None => true,
            Some(cur) => (region_rank(&r), r.size) < (region_rank(cur), cur.size),
        };
        if better {
            best.insert(b, r);
        }
    }
    best
}

enum Pick {
    Keep(Rom), // already on the card
    Copy(Rom),
}

pub fn run(o: &Options) -> Result<()> {
    if !o.target.is_dir() {
        bail!("Target folder not found: {}", o.target.display());
    }
    if !o.archive.is_dir() {
        bail!("Archive folder not found: {}", o.archive.display());
    }
    let (mut ranked, file_keep) = read_rank(&o.rank_file)?;
    // forced games first
    let mut forced: Vec<String> = o.keep.iter().map(|k| k.trim().to_uppercase()).filter(|k| k.len() >= 3).map(|k| k[..3].to_string()).collect();
    forced.extend(file_keep);
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    for c in forced.iter().chain(ranked.iter()) {
        if seen.insert(c.clone()) {
            order.push(c.clone());
        }
    }
    ranked = order;
    let forced: HashSet<String> = forced.into_iter().collect();

    println!("Reading card...");
    let target_canon = fs::canonicalize(&o.target)?;
    let card_roms = scan_roms(&o.card, true);
    let mut on_card: HashMap<String, Vec<(Rom, bool)>> = HashMap::new();
    for r in &card_roms {
        let in_target = r.path.parent().and_then(|p| fs::canonicalize(p).ok()).map(|p| p == target_canon).unwrap_or(false);
        if let Some(b) = r.base() {
            on_card.entry(b.to_string()).or_default().push((r.clone(), in_target));
        }
    }
    let target_roms: Vec<&Rom> = card_roms
        .iter()
        .filter(|r| r.path.parent().and_then(|p| fs::canonicalize(p).ok()).map(|p| p == target_canon).unwrap_or(false))
        .collect();
    let target_total: u64 = target_roms.iter().map(|r| r.size).sum();

    // Games you are playing (they have a save file) are kept first, whatever the list says.
    let mut forced = forced;
    if !o.allow_removing_saved {
        let saved: Vec<&Rom> = target_roms.iter().copied().filter(|r| has_save(r)).collect();
        if !saved.is_empty() {
            println!("Protected because they have a save file: {}", saved.iter().map(|r| r.file_name()).collect::<Vec<_>>().join(", "));
        }
        for r in saved {
            if let Some(b) = r.base() {
                if forced.insert(b.to_string()) {
                    ranked.insert(0, b.to_string());
                }
            }
        }
    }
    let free = free_space(&o.card);
    let budget = (free + target_total).saturating_sub(o.margin);
    println!("Reading archive {} ...", o.archive.display());
    let archive = index_archive(&o.archive);
    println!("  {} different games in the archive", archive.len());
    println!("Free space: {}   games in target folder: {} ({})   budget: {}", human(free), target_roms.len(), human(target_total), human(budget));

    // Choose
    let mut used = 0u64;
    let mut picks: Vec<Pick> = Vec::new();
    let mut not_available = Vec::new();
    let mut forced_missing = Vec::new();
    for code in &ranked {
        if let Some(copies) = on_card.get(code) {
            // prefer a copy outside the target folder (costs nothing), then English region
            let mut c = copies.clone();
            c.sort_by_key(|(r, t)| (!has_save(r), *t, region_rank(r)));
            let (rom, in_target) = c[0].clone();
            let cost = if in_target { rom.size } else { 0 };
            if used + cost <= budget || forced.contains(code) {
                used += cost;
                picks.push(Pick::Keep(rom));
            }
        } else if let Some(rom) = archive.get(code) {
            if used + rom.size <= budget {
                used += rom.size;
                picks.push(Pick::Copy(rom.clone()));
            } else if forced.contains(code) {
                forced_missing.push(code.clone());
            }
        } else {
            not_available.push(code.clone());
        }
    }

    let keep_paths: HashSet<PathBuf> = picks.iter().filter_map(|p| if let Pick::Keep(r) = p { Some(r.path.clone()) } else { None }).collect();
    let remove: Vec<&Rom> = target_roms.iter().copied().filter(|r| !keep_paths.contains(&r.path)).collect();
    let archive_has: HashSet<(String, u64)> = scan_roms(&o.archive, true).into_iter().filter_map(|r| r.code.map(|c| (c, r.size))).collect();
    let need_backup: Vec<&Rom> = remove.iter().copied().filter(|r| r.code.as_ref().map(|c| !archive_has.contains(&(c.clone(), r.size))).unwrap_or(true)).collect();
    let copies: Vec<&Rom> = picks.iter().filter_map(|p| if let Pick::Copy(r) = p { Some(r) } else { None }).collect();
    let kept = picks.len() - copies.len();
    let copy_size: u64 = copies.iter().map(|r| r.size).sum();
    let remove_size: u64 = remove.iter().map(|r| r.size).sum();

    println!("\n== Plan ==");
    println!("Already on the card and kept: {kept}");
    println!("To copy from the archive:     {} ({})", copies.len(), human(copy_size));
    println!("To remove from {}: {} ({})", o.target.display(), remove.len(), human(remove_size));
    println!("Backed up before removal:     {}", need_backup.len());
    println!("Expected free space after:    {}", human((free + remove_size).saturating_sub(copy_size)));
    if !forced_missing.is_empty() {
        println!("WARNING: forced games that do not fit: {}", forced_missing.join(", "));
    }
    if !not_available.is_empty() {
        println!("Not in the archive (skipped): {}", not_available.len());
    }
    println!("\n-- copy --");
    for r in &copies {
        println!("  + {}  [{} {}]", clean_rom_name(&r.file_name()), r.code.as_deref().unwrap_or("?"), r.title);
    }
    println!("-- remove --");
    for r in &remove {
        println!("  - {}", r.file_name());
    }
    for r in &need_backup {
        println!("  * backup first: {}", r.file_name());
    }

    if !o.apply {
        println!("\nPreview only, nothing was changed. Run again with --apply to do it.");
        return Ok(());
    }
    if !o.yes && !confirm("\nApply these changes to the card?") {
        println!("Cancelled.");
        return Ok(());
    }

    // 1. backup
    if !need_backup.is_empty() {
        fs::create_dir_all(&o.backup_dir)?;
        for r in &need_backup {
            let dst = o.backup_dir.join(r.file_name());
            fs::copy(&r.path, &dst).with_context(|| format!("backing up {}", r.path.display()))?;
            if fs::metadata(&dst)?.len() != r.size {
                bail!("backup of {} could not be verified; nothing was removed", r.file_name());
            }
            println!("  backed up {}", r.file_name());
        }
    }
    // 2. remove (only .nds directly in the target folder)
    let mut removed = 0;
    for r in &remove {
        let in_target = r.path.parent().and_then(|p| fs::canonicalize(p).ok()).map(|p| p == target_canon).unwrap_or(false);
        if in_target && crate::sd::is_nds(&r.path) {
            fs::remove_file(&r.path).with_context(|| format!("removing {}", r.path.display()))?;
            removed += 1;
        }
    }
    // 3. copy
    let mut added = 0;
    for (i, r) in copies.iter().enumerate() {
        let mut name = clean_rom_name(&r.file_name());
        let mut dst = o.target.join(&name);
        let mut n = 2;
        while dst.exists() {
            name = format!("{} ({n}).nds", clean_rom_name(&r.file_name()).trim_end_matches(".nds"));
            dst = o.target.join(&name);
            n += 1;
        }
        if free_space(&o.card) < r.size + 16 * 1024 * 1024 {
            println!("Card is full, stopped before {name}");
            break;
        }
        print!("  [{}/{}] {name} ... ", i + 1, copies.len());
        let tmp = dst.with_extension("nds.part");
        let res = fs::copy(&r.path, &tmp).and_then(|_| fs::rename(&tmp, &dst));
        match res {
            Ok(()) if fs::metadata(&dst).map(|m| m.len()).unwrap_or(0) == r.size => {
                println!("ok");
                added += 1;
            }
            _ => {
                let _ = fs::remove_file(&tmp);
                let _ = fs::remove_file(&dst);
                println!("FAILED");
            }
        }
    }
    println!("\nDone. Already on card: {kept} | added: {added} | removed: {removed} | free space: {}", human(free_space(&o.card)));
    Ok(())
}
