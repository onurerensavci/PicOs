//! PicOs updates itself from its GitHub releases.
//!
//! The new program is downloaded next to the running one, the running one is renamed out of
//! the way (Windows allows renaming a running exe, not overwriting it), and the new one takes
//! its name. The renamed old copy is removed the next time PicOs starts.

use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};

use crate::github::{self, Asset, Release};
use crate::util::Log;

/// The repository was called PicoTools before; GitHub sends requests for that name here.
pub const REPO: &str = "onurerensavci/PicOs";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The download for this computer.
pub fn asset_name() -> &'static str {
    if cfg!(windows) {
        "picos-windows-x64.exe"
    } else if cfg!(target_os = "macos") {
        "picos-macos"
    } else {
        "picos-linux-x64"
    }
}

/// The same download under the name it had while the app was called PicoTools.
fn old_asset_name() -> &'static str {
    if cfg!(windows) {
        "picotools-windows-x64.exe"
    } else if cfg!(target_os = "macos") {
        "picotools-macos"
    } else {
        "picotools-linux-x64"
    }
}

pub fn pick_asset(r: &Release) -> Option<&Asset> {
    r.assets.iter().find(|a| a.name.eq_ignore_ascii_case(asset_name()))
        .or_else(|| r.assets.iter().find(|a| a.name.eq_ignore_ascii_case(old_asset_name())))
}

/// The latest release when it is newer than this program.
pub fn check() -> Result<Option<Release>> {
    let r = github::latest_release(REPO)?;
    Ok((github::is_newer(&r.tag_name, VERSION) && pick_asset(&r).is_some()).then_some(r))
}

fn old_path(exe: &std::path::Path) -> PathBuf {
    exe.with_extension(if cfg!(windows) { "old.exe" } else { "old" })
}

/// Removes the copy left behind by the last update.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(old_path(&exe));
    }
}

/// Replaces the running program with the release's download. Returns the new program's path;
/// the caller restarts into it.
pub fn apply(r: &Release, log: Log, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<PathBuf> {
    let asset = pick_asset(r).with_context(|| format!("release {} has no {}", r.tag_name, asset_name()))?;
    let exe = std::env::current_exe()?.canonicalize()?;
    log(format!("Downloading {} {}", asset.name, r.tag_name));
    let data = github::download(&asset.browser_download_url, progress)?;
    if data.len() < 1_000_000 || (asset.size > 0 && data.len() as u64 != asset.size) {
        bail!("the download looks incomplete ({} bytes); nothing was changed", data.len());
    }
    let new = exe.with_extension("new");
    fs::write(&new, &data).with_context(|| format!("writing {}", new.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
    }
    let old = old_path(&exe);
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old).context("could not move the running program aside (is the folder read-only?)")?;
    if let Err(e) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        bail!("could not put the new version in place: {e}");
    }
    log(format!("Updated to {}", r.tag_name));
    Ok(exe)
}

/// Starts the given program (the freshly updated one) and lets the caller exit.
pub fn restart(exe: &std::path::Path) -> Result<()> {
    std::process::Command::new(exe).spawn().context("starting the new version")?;
    Ok(())
}

pub fn run_cli(yes: bool) -> Result<()> {
    println!("PicOs {VERSION}");
    match check()? {
        None => println!("You have the latest version."),
        Some(r) => {
            println!("New version: {} ({})", r.title(), r.date());
            if yes || crate::util::confirm("Update now?") {
                apply(&r, &|s| println!("{s}"), &|_, _| {})?;
                println!("Done. Start PicOs again to use the new version.");
            }
        }
    }
    Ok(())
}
