//! Cuts the unused padding off the end of DS game files.
//!
//! A game's header says how much of the file is used; a dump is padded out to the size of
//! the cartridge's chip with 0xFF (or 0x00) after that. Only that padding goes: a file is
//! left alone unless every byte past the end is the same filler, so nothing a game reads
//! can be lost.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::sd::scan_roms;
use crate::util::{human, Log};

/// The download play signature some games carry right after the used part.
const RSA_LEN: u64 = 0x88;

pub struct Trimmable {
    pub path: PathBuf,
    pub size: u64,
    pub keep: u64,
}

fn u32_at(buf: &[u8], off: usize) -> u64 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]) as u64
}

/// The size the file can be cut to, when that is smaller than it is and safe.
pub fn analyze(path: &Path) -> Option<u64> {
    let mut f = File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let mut header = [0u8; 0x214];
    f.read_exact(&mut header).ok()?;
    let mut keep = u32_at(&header, 0x80);
    // a DSi-enhanced game counts its DSi part separately
    if header[0x12] & 0x02 != 0 {
        keep = keep.max(u32_at(&header, 0x210));
    }
    if keep < 0x4000 || keep >= size {
        return None;
    }
    let mut tail = Vec::with_capacity((size - keep) as usize);
    f.seek(SeekFrom::Start(keep)).ok()?;
    f.read_to_end(&mut tail).ok()?;
    let mut start = 0usize;
    if tail.len() >= RSA_LEN as usize && &tail[..2] == b"ac" {
        start = RSA_LEN as usize;
        keep += RSA_LEN;
    }
    let rest = &tail[start..];
    let filler = *rest.first()?;
    if (filler != 0xFF && filler != 0x00) || rest.iter().any(|&b| b != filler) {
        return None;
    }
    // whole megabytes or nothing: a few stray bytes are not worth touching a file for
    (size - keep >= 1024 * 1024).then_some(keep)
}

pub fn find(card: &Path) -> Vec<Trimmable> {
    scan_roms(card, true).into_iter().filter_map(|r| analyze(&r.path).map(|keep| Trimmable { path: r.path, size: r.size, keep })).collect()
}

/// Trims every game on the card that can be; returns how many and the bytes freed.
pub fn run(card: &Path, apply: bool, log: Log, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<(usize, u64)> {
    let list = find(card);
    let mut freed = 0u64;
    for (n, t) in list.iter().enumerate() {
        progress(n, list.len());
        let rel = t.path.strip_prefix(card).unwrap_or(&t.path);
        if apply {
            let attrs = fs::metadata(&t.path)?.permissions();
            if attrs.readonly() {
                log(format!("  skipped (read-only) {}", rel.display()));
                continue;
            }
            let f = OpenOptions::new().write(true).open(&t.path).with_context(|| format!("opening {}", t.path.display()))?;
            f.set_len(t.keep).with_context(|| format!("trimming {}", t.path.display()))?;
            f.sync_all().ok();
        }
        freed += t.size - t.keep;
        log(format!("  {} {}  {} -> {}", if apply { "trimmed" } else { "can trim" }, rel.display(), human(t.size), human(t.keep)));
    }
    progress(list.len(), list.len());
    log(format!("{} {} in {} games.", if apply { "Freed" } else { "Trimming would free" }, human(freed), list.len()));
    Ok((list.len(), freed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn rom(dir: &Path, name: &str, used: u32, tail: &[u8]) -> PathBuf {
        let mut data = vec![0x11u8; used as usize];
        data[0x80..0x84].copy_from_slice(&used.to_le_bytes());
        data[0x12] = 0;
        data.extend_from_slice(tail);
        let p = dir.join(name);
        File::create(&p).unwrap().write_all(&data).unwrap();
        p
    }

    #[test]
    fn trims_only_pure_padding() {
        let dir = std::env::temp_dir().join(format!("picotools-trim-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mb = 1024 * 1024;
        let padded = rom(&dir, "a.nds", 0x8000, &vec![0xFF; 2 * mb]);
        assert_eq!(analyze(&padded), Some(0x8000));
        let mut dirty = vec![0xFF; 2 * mb];
        dirty[mb] = 0x42;
        assert_eq!(analyze(&rom(&dir, "b.nds", 0x8000, &dirty)), None);
        let mut signed = vec![0xFF; 2 * mb];
        signed[..2].copy_from_slice(b"ac");
        signed[2..0x88].fill(0x33);
        assert_eq!(analyze(&rom(&dir, "c.nds", 0x8000, &signed)), Some(0x8000 + 0x88));
        assert_eq!(analyze(&rom(&dir, "d.nds", 0x8000, &[0xFF; 100])), None);
        fs::remove_dir_all(&dir).ok();
    }
}
