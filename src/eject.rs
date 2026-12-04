//! Safely removes the SD card, so nobody has to go through Windows' tray icon.
//!
//! Windows: flush, lock and dismount the volume, then ask the reader to eject the
//! media. Once the volume is dismounted the card is safe to pull even if the reader
//! can't eject. Linux: udisksctl unmount + power-off. macOS: diskutil eject.

use std::path::Path;

use anyhow::{bail, Result};

#[cfg(windows)]
pub fn eject(card: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FlushFileBuffers, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA, IOCTL_STORAGE_MEDIA_REMOVAL};
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let s = card.to_string_lossy();
    let letter = s.chars().next().filter(|c| c.is_ascii_alphabetic() && s.chars().nth(1) == Some(':'));
    let Some(letter) = letter else { bail!("{s} is not a drive letter; eject it from Windows instead") };
    let device: Vec<u16> = std::ffi::OsStr::new(&format!("\\\\.\\{}:", letter.to_ascii_uppercase()))
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let h = CreateFileW(device.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            bail!("could not open drive {letter}: (is it still plugged in?)");
        }
        let mut bytes = 0u32;
        let io = |code: u32, input: *const core::ffi::c_void, len: u32, bytes: &mut u32| {
            DeviceIoControl(h, code, input, len, null_mut(), 0, bytes, null_mut()) != 0
        };
        FlushFileBuffers(h);
        // Explorer or an antivirus may hold the card for a moment
        let mut locked = false;
        for _ in 0..20 {
            if io(FSCTL_LOCK_VOLUME, null(), 0, &mut bytes) {
                locked = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        if !locked {
            CloseHandle(h);
            bail!("the card is in use by another program (an open folder or file on it?); close it and try again");
        }
        if !io(FSCTL_DISMOUNT_VOLUME, null(), 0, &mut bytes) {
            CloseHandle(h);
            bail!("Windows would not let go of the card; try again in a moment");
        }
        // allow removal, then eject; a reader that can't eject still leaves it safe
        let allow: u8 = 0;
        io(IOCTL_STORAGE_MEDIA_REMOVAL, &allow as *const u8 as *const core::ffi::c_void, 1, &mut bytes);
        io(IOCTL_STORAGE_EJECT_MEDIA, null(), 0, &mut bytes);
        CloseHandle(h);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn eject(card: &Path) -> Result<()> {
    let out = std::process::Command::new("diskutil").arg("eject").arg(card).output()?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn eject(card: &Path) -> Result<()> {
    use std::process::Command;
    let src = Command::new("findmnt").args(["-n", "-o", "SOURCE", "--target"]).arg(card).output()?;
    let dev = String::from_utf8_lossy(&src.stdout).trim().to_string();
    if dev.is_empty() || !dev.starts_with("/dev/") {
        bail!("could not find the device behind {}", card.display());
    }
    let out = Command::new("udisksctl").args(["unmount", "-b", &dev]).output()?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    // the whole disk, e.g. /dev/sdb for /dev/sdb1, so the reader powers down
    let disk = dev.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('p').to_string();
    let _ = Command::new("udisksctl").args(["power-off", "-b", &disk]).output();
    Ok(())
}
