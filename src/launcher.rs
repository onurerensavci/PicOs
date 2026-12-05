//! Installs and updates Pico Launcher (`_picoboot.nds` at the card root) from GitHub releases.
//!
//! Only the launcher file and the themes that come with it are written. Settings, play
//! data, covers, scores, saves and Pico Loader are never touched. The old launcher is
//! copied to the PC first, so every update can be undone.

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::github::{self, Asset, Release};
use crate::util::{Log, Progress};

/// Where launcher builds come from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Channel {
    /// Pico Launcher Enhanced with review scores and the publisher filter.
    #[default]
    PicOs,
    /// rasalopa's Pico Launcher Enhanced, as released.
    Official,
}

impl Channel {
    pub const ALL: [Channel; 2] = [Channel::PicOs, Channel::Official];
    pub fn repo(self) -> &'static str {
        match self {
            Channel::PicOs => "onurerensavci/pico-launcher-enhanced",
            Channel::Official => "rasalopa/pico-launcher-enhanced",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Channel::PicOs => "PicOs edition (scores + publisher filter)",
            Channel::Official => "Official Pico Launcher Enhanced",
        }
    }
    pub fn parse(s: &str) -> Option<Channel> {
        match s.to_lowercase().as_str() {
            "picos" | "picotools" | "plus" | "edition" => Some(Channel::PicOs),
            "official" | "rasalopa" | "enhanced" => Some(Channel::Official),
            _ => None,
        }
    }
}

/// Kept from when the app was called PicoTools, so cards it installed on are still known.
const MARKER: &str = "picotools-launcher.json";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Marker {
    pub repo: String,
    pub tag: String,
    pub title: String,
    pub sha256: String,
    pub installed: String,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub path: PathBuf,
    pub exists: bool,
    pub size: u64,
    pub sha256: String,
    /// What PicOs installed, when the file on the card is still that one.
    pub marker: Option<Marker>,
}

pub fn boot_path(card: &Path) -> PathBuf {
    card.join("_picoboot.nds")
}

fn marker_path(card: &Path) -> PathBuf {
    card.join("_pico").join(MARKER)
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn status(card: &Path) -> Status {
    let path = boot_path(card);
    let data = fs::read(&path).ok();
    let sha = data.as_deref().map(sha256_hex).unwrap_or_default();
    let marker = fs::read_to_string(marker_path(card))
        .ok()
        .and_then(|s| serde_json::from_str::<Marker>(&s).ok())
        .filter(|m| !sha.is_empty() && m.sha256 == sha);
    Status { exists: data.is_some(), size: data.as_ref().map(|d| d.len() as u64).unwrap_or(0), sha256: sha, marker, path }
}

/// The download of a release that holds the launcher.
pub fn pick_asset(r: &Release) -> Option<&Asset> {
    let lower = |a: &Asset| a.name.to_lowercase();
    r.assets
        .iter()
        .find(|a| lower(a).ends_with(".zip") && lower(a).contains("launcher"))
        .or_else(|| r.assets.iter().find(|a| matches!(lower(a).as_str(), "_picoboot.nds" | "launcher.nds")))
}

/// NDS header check: the CRC-16 at 0x15E over the first 0x15E bytes.
pub fn valid_nds(data: &[u8]) -> bool {
    if data.len() < 0x8000 {
        return false;
    }
    let mut crc: u16 = 0xFFFF;
    for &b in &data[..0x15E] {
        crc ^= b as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xA001 } else { crc >> 1 };
        }
    }
    crc == u16::from_le_bytes([data[0x15E], data[0x15F]])
}

pub struct Package {
    pub launcher: Vec<u8>,
    /// Theme files, path relative to the card root (`_pico/themes/...`).
    pub themes: Vec<(String, Vec<u8>)>,
}

pub fn unpack(name: &str, data: Vec<u8>) -> Result<Package> {
    if !name.to_lowercase().ends_with(".zip") {
        return Ok(Package { launcher: data, themes: Vec::new() });
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).context("the download is not a valid zip")?;
    let mut launcher = None;
    let mut themes = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if !f.is_file() {
            continue;
        }
        let Some(path) = f.enclosed_name() else { continue };
        let parts: Vec<String> = path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        // releases put everything either at the zip root or inside one folder
        let start = parts.iter().position(|p| p.eq_ignore_ascii_case("_pico")).or_else(|| {
            parts.iter().position(|p| p.eq_ignore_ascii_case("LAUNCHER.nds") || p.eq_ignore_ascii_case("_picoboot.nds"))
        });
        let Some(start) = start else { continue };
        let rel = &parts[start..];
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        if rel.len() == 1 {
            launcher = Some(buf);
        } else if rel.len() >= 3 && rel[1].eq_ignore_ascii_case("themes") {
            themes.push((rel.join("/"), buf));
        }
    }
    let Some(launcher) = launcher else { bail!("no LAUNCHER.nds in the download") };
    Ok(Package { launcher, themes })
}

pub fn backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("LauncherBackups")
}

/// Copies the card's launcher to the PC. Returns the folder it went to.
pub fn backup_current(card: &Path, data_dir: &Path, log: Log) -> Result<Option<PathBuf>> {
    let st = status(card);
    if !st.exists {
        return Ok(None);
    }
    let label = st.marker.as_ref().map(|m| m.tag.clone()).unwrap_or_else(|| format!("unknown-{}", &st.sha256[..8]));
    let dir = backups_dir(data_dir).join(format!("{}_{}", chrono::Local::now().format("%Y-%m-%d_%H%M%S"), sanitize(&label)));
    fs::create_dir_all(&dir)?;
    fs::copy(&st.path, dir.join("_picoboot.nds"))?;
    if let Some(m) = &st.marker {
        fs::write(dir.join(MARKER), serde_json::to_string_pretty(m)?)?;
    }
    log(format!("Old launcher saved to {}", dir.display()));
    Ok(Some(dir))
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect()
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("picos-tmp");
    fs::write(&tmp, data).with_context(|| format!("writing {}", tmp.display()))?;
    // on FAT the rename fails while the target exists, and Windows won't delete a read-only file
    if let Ok(m) = fs::metadata(path) {
        let mut perm = m.permissions();
        if perm.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            let _ = fs::set_permissions(path, perm);
        }
    }
    let _ = fs::remove_file(path);
    fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[allow(dead_code)]
pub struct InstallResult {
    pub tag: String,
    pub themes: usize,
    pub backup: Option<PathBuf>,
}

/// Downloads `release` and puts its launcher on the card.
pub fn install(card: &Path, repo: &str, release: &Release, data_dir: &Path, log: Log, progress: Progress) -> Result<InstallResult> {
    let asset = pick_asset(release).with_context(|| format!("release {} has no launcher download", release.tag_name))?;
    log(format!("Downloading {} ({} KB)", asset.name, asset.size / 1024));
    let data = github::download(&asset.browser_download_url, progress)?;
    let pkg = unpack(&asset.name, data)?;
    if !valid_nds(&pkg.launcher) {
        bail!("the downloaded launcher is damaged (header check failed); nothing was changed");
    }
    let backup = backup_current(card, data_dir, log)?;
    write_atomic(&boot_path(card), &pkg.launcher)?;
    if fs::read(boot_path(card))? != pkg.launcher {
        bail!("the launcher on the card does not match the download; restore the backup from {}", backup.map(|b| b.display().to_string()).unwrap_or_default());
    }
    log(format!("Wrote {}", boot_path(card).display()));
    for (rel, bytes) in &pkg.themes {
        write_atomic(&card.join(rel), bytes)?;
    }
    if !pkg.themes.is_empty() {
        log(format!("Updated {} theme files", pkg.themes.len()));
    }
    let marker = Marker {
        repo: repo.to_string(),
        tag: release.tag_name.clone(),
        title: release.title(),
        sha256: sha256_hex(&pkg.launcher),
        installed: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
    };
    write_atomic(&marker_path(card), serde_json::to_string_pretty(&marker)?.as_bytes())?;
    Ok(InstallResult { tag: release.tag_name.clone(), themes: pkg.themes.len(), backup })
}

#[derive(Clone, Debug)]
pub struct Backup {
    pub dir: PathBuf,
    pub label: String,
}

pub fn list_backups(data_dir: &Path) -> Vec<Backup> {
    let mut v: Vec<Backup> = fs::read_dir(backups_dir(data_dir))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("_picoboot.nds").is_file())
        .map(|e| Backup { label: e.file_name().to_string_lossy().into_owned(), dir: e.path() })
        .collect();
    v.sort_by(|a, b| b.label.cmp(&a.label));
    v
}

/// Puts a backed-up launcher back on the card (the current one is backed up first).
pub fn restore(card: &Path, backup: &Backup, data_dir: &Path, log: Log) -> Result<()> {
    let data = fs::read(backup.dir.join("_picoboot.nds"))?;
    if !valid_nds(&data) {
        bail!("that backup is damaged");
    }
    backup_current(card, data_dir, log)?;
    write_atomic(&boot_path(card), &data)?;
    match fs::read_to_string(backup.dir.join(MARKER)) {
        Ok(m) => write_atomic(&marker_path(card), m.as_bytes())?,
        Err(_) => {
            let _ = fs::remove_file(marker_path(card));
        }
    }
    log(format!("Restored the launcher from {}", backup.dir.display()));
    Ok(())
}

pub fn run_cli(card: &Path, action: &str, channel: Channel, yes: bool, data_dir: &Path) -> Result<()> {
    let log = |s: String| println!("{s}");
    let st = status(card);
    match &st.marker {
        Some(m) => println!("On the card: {} ({})", m.title, m.repo),
        None if st.exists => println!("On the card: a launcher PicOs did not install (sha256 {}…)", &st.sha256[..12]),
        None => println!("No _picoboot.nds on the card"),
    }
    match action {
        "status" => {
            let r = github::latest_release(channel.repo())?;
            println!("Latest {}: {} ({})", channel.label(), r.title(), r.date());
            if st.marker.as_ref().map(|m| m.tag == r.tag_name && m.repo == channel.repo()).unwrap_or(false) {
                println!("Up to date.");
            }
            Ok(())
        }
        "update" => {
            let r = github::latest_release(channel.repo())?;
            println!("Latest {}: {} ({})", channel.label(), r.title(), r.date());
            if !yes && !crate::util::confirm(&format!("Install it on {}?", card.display())) {
                return Ok(());
            }
            let res = install(card, channel.repo(), &r, data_dir, &log, &|_, _| {})?;
            println!("Installed {}.", res.tag);
            Ok(())
        }
        "restore" => {
            let b = list_backups(data_dir);
            let Some(first) = b.first() else { bail!("no launcher backups in {}", backups_dir(data_dir).display()) };
            if !yes && !crate::util::confirm(&format!("Put back {}?", first.label)) {
                return Ok(());
            }
            restore(card, first, data_dir, &log)
        }
        _ => bail!("unknown action {action} (status, update or restore)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_check() {
        let mut d = vec![0u8; 0x8000];
        d[..12].copy_from_slice(b"PICOLAUNCHER");
        assert!(!valid_nds(&d));
        let mut crc: u16 = 0xFFFF;
        for &b in &d[..0x15E] {
            crc ^= b as u16;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xA001 } else { crc >> 1 };
            }
        }
        d[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        assert!(valid_nds(&d));
    }
}
