use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::sd::scan_saves;
use crate::util::{human, Log};

const STAMP: &str = "%Y-%m-%d_%H%M%S";

pub struct BackupInfo {
    pub path: PathBuf,
    pub name: String,
    pub files: usize,
    pub size: u64,
}

/// Backup folders under `dest`, oldest first.
pub fn list_backups(dest: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dest)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.file_name().map(|n| chrono::NaiveDateTime::parse_from_str(&n.to_string_lossy(), STAMP).is_ok()).unwrap_or(false))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Newest first, with file counts and sizes.
pub fn backup_infos(dest: &Path) -> Vec<BackupInfo> {
    list_backups(dest)
        .into_iter()
        .rev()
        .map(|b| {
            let files: Vec<_> = walkdir::WalkDir::new(&b).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_file()).collect();
            let size = files.iter().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum();
            BackupInfo { name: b.file_name().unwrap().to_string_lossy().into_owned(), files: files.len(), size, path: b }
        })
        .collect()
}

fn same_as(card: &Path, saves: &[PathBuf], backup: &Path) -> bool {
    let mut count = 0usize;
    for s in saves {
        let rel = s.strip_prefix(card).unwrap_or(s);
        match (fs::read(s), fs::read(backup.join(rel))) {
            (Ok(a), Ok(b)) if a == b => count += 1,
            _ => return false,
        }
    }
    let in_backup = walkdir::WalkDir::new(backup).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_file()).count();
    count == in_backup
}

/// Copy every save file on the card into `dest/<timestamp>/<same relative path>`.
/// Skips the backup when nothing changed since the newest one; keeps the newest `keep` backups.
pub fn backup(card: &Path, dest: &Path, keep: usize, log: Log) -> Result<Option<PathBuf>> {
    let saves = scan_saves(card);
    if saves.is_empty() {
        log(format!("No save files found on {}.", card.display()));
        return Ok(None);
    }
    fs::create_dir_all(dest).with_context(|| format!("creating {}", dest.display()))?;
    if let Some(last) = list_backups(dest).last() {
        if same_as(card, &saves, last) {
            log(format!("Saves unchanged since the last backup ({}). Nothing to do.", last.file_name().unwrap().to_string_lossy()));
            return Ok(None);
        }
    }
    // a backup is never written into an existing one: a second one in the same second waits
    let mut target = dest.join(chrono::Local::now().format(STAMP).to_string());
    while target.exists() {
        std::thread::sleep(std::time::Duration::from_millis(250));
        target = dest.join(chrono::Local::now().format(STAMP).to_string());
    }
    let mut total = 0u64;
    for s in &saves {
        let rel = s.strip_prefix(card).unwrap_or(s);
        let out = target.join(rel);
        if let Some(p) = out.parent() {
            fs::create_dir_all(p)?;
        }
        fs::copy(s, &out).with_context(|| format!("copying {}", s.display()))?;
        if fs::read(s)? != fs::read(&out)? {
            anyhow::bail!("verification failed for {}", out.display());
        }
        total += fs::metadata(&out)?.len();
        log(format!("  + {}", rel.display()));
    }
    log(format!("Backed up {} save files ({}) to {}", saves.len(), human(total), target.display()));

    if keep > 0 {
        let all = list_backups(dest);
        if all.len() > keep {
            for old in &all[..all.len() - keep] {
                fs::remove_dir_all(old).ok();
                log(format!("  removed old backup {}", old.file_name().unwrap().to_string_lossy()));
            }
        }
    }
    Ok(Some(target))
}

pub fn print_list(dest: &Path) {
    let all = backup_infos(dest);
    if all.is_empty() {
        println!("No backups in {}", dest.display());
        return;
    }
    println!("Backups in {}:", dest.display());
    for b in all {
        println!("  {}  {} files, {}", b.name, b.files, human(b.size));
    }
    println!("To restore, copy the files from a backup folder back to the same place on the card.");
}

/// Puts the files of a backup back where they were on the card. What is on the card
/// now is backed up first, so a restore can itself be undone.
pub fn restore(card: &Path, backup_dir: &Path, dest: &Path, log: Log) -> Result<usize> {
    if !backup_dir.is_dir() {
        anyhow::bail!("{} is not a backup folder", backup_dir.display());
    }
    if let Some(p) = backup(card, dest, 0, log)? {
        log(format!("The saves on the card were backed up to {} first.", p.file_name().unwrap().to_string_lossy()));
    }
    let mut count = 0usize;
    for e in walkdir::WalkDir::new(backup_dir).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_file()) {
        let rel = e.path().strip_prefix(backup_dir).unwrap_or(e.path());
        let out = card.join(rel);
        if let Some(p) = out.parent() {
            fs::create_dir_all(p)?;
        }
        fs::copy(e.path(), &out).with_context(|| format!("copying {}", rel.display()))?;
        if fs::read(e.path())? != fs::read(&out)? {
            anyhow::bail!("verification failed for {}", out.display());
        }
        count += 1;
        log(format!("  restored {}", rel.display()));
    }
    Ok(count)
}
