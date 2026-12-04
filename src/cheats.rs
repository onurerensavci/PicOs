//! Puts a cheat database where the launcher looks for it: /_pico/usrcheat.dat.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

/// The thread the current database is published in.
pub const SOURCE_URL: &str = "https://gbatemp.net/threads/deadskullzjrs-nds-i-cheat-databases.488711/";

const MAGIC: &[u8] = b"R4 CheatCode";

pub fn target(card: &Path) -> PathBuf {
    card.join("_pico").join("usrcheat.dat")
}

pub fn is_database(path: &Path) -> bool {
    let mut head = [0u8; 12];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == MAGIC
}

/// Copies a usrcheat.dat onto the card, after checking that it is one.
pub fn install(card: &Path, file: &Path) -> Result<u64> {
    if !is_database(file) {
        bail!("{} is not a usrcheat.dat cheat database", file.display());
    }
    let to = target(card);
    fs::create_dir_all(to.parent().unwrap())?;
    let tmp = to.with_extension("dat.new");
    let size = fs::copy(file, &tmp).with_context(|| format!("copying to {}", tmp.display()))?;
    if fs::read(file)? != fs::read(&tmp)? {
        fs::remove_file(&tmp).ok();
        bail!("the copy on the card does not match the file");
    }
    fs::rename(&tmp, &to).or_else(|_| {
        fs::remove_file(&to).ok();
        fs::rename(&tmp, &to)
    })?;
    Ok(size)
}
