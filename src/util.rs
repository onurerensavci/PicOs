use std::io::{self, Write};
use std::path::Path;

/// Message sink (println in the CLI, the log panel in the GUI).
pub type Log<'a> = &'a (dyn Fn(String) + Sync);
/// Progress sink: (done, total).
pub type Progress<'a> = &'a (dyn Fn(usize, usize) + Sync);

pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.1} {}", v, UNITS[i])
    }
}

pub fn free_space(path: &Path) -> u64 {
    fs4::available_space(path).unwrap_or(0)
}

pub fn total_space(path: &Path) -> u64 {
    fs4::total_space(path).unwrap_or(0)
}

pub fn prompt(msg: &str) -> String {
    print!("{msg}");
    let _ = io::stdout().flush();
    let mut s = String::new();
    let _ = io::stdin().read_line(&mut s);
    s.trim().to_string()
}

pub fn confirm(msg: &str) -> bool {
    matches!(prompt(&format!("{msg} [y/N]: ")).to_lowercase().as_str(), "y" | "yes" | "e" | "evet")
}

/// Turn a scene-style ROM file name into a clean one:
/// "0121 - Castlevania - Dawn of Sorrow (U) (Legacy).nds" -> "Castlevania - Dawn of Sorrow.nds"
pub fn clean_rom_name(file_name: &str) -> String {
    let (stem, ext) = match file_name.rfind('.') {
        Some(i) => (&file_name[..i], &file_name[i..]),
        None => (file_name, ""),
    };
    let mut s = stem.to_string();
    // leading release number "1234 - "
    let b = s.as_bytes();
    if b.len() > 7 && b[..4].iter().all(|c| c.is_ascii_digit()) && &s[4..7] == " - " {
        s = s[7..].to_string();
    }
    // drop "(...)" and "[...]" groups
    let mut out = String::with_capacity(s.len());
    let mut depth = 0i32;
    for ch in s.chars() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let mut out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // characters FAT32 / Windows do not like
    out.retain(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'));
    if out.is_empty() {
        out = stem.to_string();
    }
    format!("{}{}", out.trim(), ext.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clean_names() {
        assert_eq!(
            clean_rom_name("0121 - Castlevania - Dawn of Sorrow (U) (Legacy).nds"),
            "Castlevania - Dawn of Sorrow.nds"
        );
        assert_eq!(
            clean_rom_name("1456 - The Legend of Zelda - Phantom Hourglass (U)(iND).NDS"),
            "The Legend of Zelda - Phantom Hourglass.nds"
        );
        assert_eq!(clean_rom_name("Mario Kart DS.nds"), "Mario Kart DS.nds");
    }
}
