//! Writes `/_pico/scores.txt` for Pico Launcher (PicoTools edition): the Metascore and the
//! publisher of every game on the card, so the launcher can show scores, sort by them and
//! filter by publisher.
//!
//! Line format: `<score or ->\t<file name>\t<publisher>`. The launcher matches games by file
//! name, so a renamed game needs the file written again.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::games;
use crate::sd::scan_roms;
use crate::util::Log;

#[derive(Clone, Debug)]
pub struct Line {
    pub file: String,
    pub score: Option<u8>,
    pub publisher: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub lines: Vec<Line>,
    pub games: usize,
    pub with_score: usize,
    pub with_publisher: usize,
    /// Publishers and their game counts, most games first.
    pub publishers: Vec<(String, usize)>,
}

pub fn scores_path(card: &Path) -> PathBuf {
    card.join("_pico").join("scores.txt")
}

/// Scores (and publishers) already in the card's file, so hand-written entries survive.
fn existing(card: &Path) -> HashMap<String, (Option<u8>, Option<String>)> {
    let mut m = HashMap::new();
    let Ok(text) = fs::read_to_string(scores_path(card)) else { return m };
    for line in text.trim_start_matches('\u{feff}').lines() {
        if line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 2 || f[1].is_empty() {
            continue;
        }
        let score = f[0].trim().parse::<u8>().ok().filter(|s| *s <= 100);
        let publisher = f.get(2).map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        m.insert(f[1].to_lowercase(), (score, publisher));
    }
    m
}

pub fn preview(card: &Path) -> Preview {
    let old = existing(card);
    let mut seen = std::collections::HashSet::new();
    let mut lines = Vec::new();
    for rom in scan_roms(card, true) {
        let file = rom.file_name();
        if !seen.insert(file.to_lowercase()) {
            continue;
        }
        let prev = old.get(&file.to_lowercase());
        let score = games::score_of(rom.code.as_deref()).map(|s| s.score).or_else(|| prev.and_then(|p| p.0));
        let publisher = games::publisher(rom.maker.as_deref())
            .map(str::to_string)
            .or_else(|| prev.and_then(|p| p.1.clone()));
        lines.push(Line { file, score, publisher });
    }
    lines.sort_by_key(|l| l.file.to_lowercase());
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for l in &lines {
        if let Some(p) = &l.publisher {
            *counts.entry(p.clone()).or_default() += 1;
        }
    }
    let mut publishers: Vec<_> = counts.into_iter().collect();
    publishers.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    Preview {
        games: lines.len(),
        with_score: lines.iter().filter(|l| l.score.is_some()).count(),
        with_publisher: lines.iter().filter(|l| l.publisher.is_some()).count(),
        publishers,
        lines,
    }
}

/// Writes the file, keeping a copy of the old one in `backup_dir`.
pub fn write(card: &Path, p: &Preview, backup_dir: &Path, log: Log) -> Result<PathBuf> {
    let path = scores_path(card);
    if path.is_file() {
        let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S");
        fs::create_dir_all(backup_dir)?;
        let b = backup_dir.join(format!("scores_{stamp}.txt"));
        fs::copy(&path, &b).with_context(|| format!("backing up {}", path.display()))?;
        log(format!("Old scores.txt saved to {}", b.display()));
    }
    let mut out = String::from("# score<TAB>file name<TAB>publisher  (written by PicoTools; \"-\" = no score)\r\n");
    for l in &p.lines {
        if l.score.is_none() && l.publisher.is_none() {
            continue;
        }
        let s = l.score.map(|s| s.to_string()).unwrap_or_else(|| "-".into());
        out.push_str(&format!("{s}\t{}\t{}\r\n", l.file, l.publisher.as_deref().unwrap_or("")));
    }
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("txt.tmp");
    fs::write(&tmp, out)?;
    fs::rename(&tmp, &path)?;
    log(format!("Wrote {} ({} games, {} with a score, {} publishers)", path.display(), p.games, p.with_score, p.publishers.len()));
    Ok(path)
}

pub fn run_cli(card: &Path, dry_run: bool, backup_dir: &Path) -> Result<()> {
    let p = preview(card);
    println!("{} games: {} with a Metascore, {} with a publisher", p.games, p.with_score, p.with_publisher);
    for (name, n) in p.publishers.iter().take(12) {
        println!("  {n:>4}  {name}");
    }
    if dry_run {
        println!("(dry run: nothing written)");
        return Ok(());
    }
    write(card, &p, backup_dir, &|s| println!("{s}"))?;
    Ok(())
}
