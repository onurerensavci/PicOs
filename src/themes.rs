//! The launcher's themes on the card: what each one is, a small picture of it, which
//! one is in use, and where to find more.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::Value;

use crate::cardsettings;

#[derive(Clone, Debug)]
pub struct Theme {
    /// The folder under /_pico/themes, which is what settings.json names.
    pub folder: String,
    pub dir: PathBuf,
    /// From theme.json, or the folder's name.
    pub name: String,
    pub author: Option<String>,
    /// A custom theme has its own pictures; a Material one is drawn from a colour.
    pub custom: bool,
    pub color: [u8; 3],
    pub dark: bool,
    pub music: bool,
}

/// Places to get themes from, with a line on each.
pub const LINKS: &[(&str, &str, &str)] = &[
    ("Flashcart Themes", "https://themes.flashcarts.net/pico/", "The biggest catalogue of Pico Launcher themes, with previews"),
    ("ChannelHealthy5892's themes", "https://github.com/Yabagobi/ChannelHealthy5892-dspico-themes", "SteamPico, Sillycat, BSOD, Game & Watch and more"),
    ("Theme Creator", "https://github.com/santiagovalencia109/pl-Theme-Creator", "Make your own from any picture, music included (runs in your browser from a local web server)"),
    ("How themes work", "https://github.com/LNH-team/pico-launcher/blob/develop/docs/Themes.md", "The theme.json fields and files, from the launcher's makers"),
];

fn read_json(dir: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(dir.join("theme.json")).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn list(card: &Path) -> Vec<Theme> {
    let root = card.join("_pico").join("themes");
    let mut out: Vec<Theme> = std::fs::read_dir(&root)
        .map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|e| {
            let dir = e.path();
            let folder = e.file_name().to_string_lossy().into_owned();
            let j = read_json(&dir).unwrap_or(Value::Null);
            let s = |k: &str| j.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|v| !v.is_empty()).map(String::from);
            let c = j.get("primaryColor");
            let ch = |k: &str, d: u8| c.and_then(|c| c.get(k)).and_then(|v| v.as_u64()).map(|v| v.min(255) as u8).unwrap_or(d);
            Theme {
                name: s("name").unwrap_or_else(|| folder.clone()),
                author: s("author"),
                custom: s("type").map(|t| t.eq_ignore_ascii_case("custom")).unwrap_or(false),
                color: [ch("r", 0x6f), ch("g", 0x7b), ch("b", 0xf7)],
                dark: j.get("darkTheme").and_then(|v| v.as_bool()).unwrap_or(true),
                music: dir.join("bgm").is_dir() || dir.join("bgm.bcstm").is_file(),
                folder,
                dir,
            }
        })
        .collect();
    out.sort_by_key(|t| t.name.to_lowercase());
    out
}

/// The theme's top screen as 128 by 96 RGBA, halved from its 256 by 192 picture in the
/// DS's 15-bit colour (preview.bin, else topbg.bin). None for a theme without one.
pub fn preview(theme: &Theme) -> Option<(usize, usize, Vec<u8>)> {
    let data = ["preview.bin", "topbg.bin"].iter().find_map(|f| std::fs::read(theme.dir.join(f)).ok().filter(|d| d.len() >= 256 * 192 * 2))?;
    let px = |x: usize, y: usize| -> [u32; 3] {
        let v = u16::from_le_bytes([data[(y * 256 + x) * 2], data[(y * 256 + x) * 2 + 1]]) as u32;
        let c = |s: u32| ((v >> s) & 31) * 255 / 31;
        [c(0), c(5), c(10)]
    };
    let (w, h) = (128, 96);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = px(x * 2 + dx, y * 2 + dy);
                for i in 0..3 {
                    sum[i] += p[i];
                }
            }
            out.extend_from_slice(&[(sum[0] / 4) as u8, (sum[1] / 4) as u8, (sum[2] / 4) as u8, 255]);
        }
    }
    Some((w, h, out))
}

/// The folder of the theme settings.json names.
pub fn current(card: &Path) -> Option<String> {
    cardsettings::get_str(card, "theme")
}

pub fn set_current(card: &Path, folder: &str) -> Result<()> {
    cardsettings::set(card, "theme", Some(Value::String(folder.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_themes_and_previews() {
        let card = std::env::temp_dir().join(format!("picos-themes-{}", std::process::id()));
        let a = card.join("_pico/themes/neon");
        std::fs::create_dir_all(a.join("bgm")).unwrap();
        std::fs::write(a.join("theme.json"), r#"{"type":"custom","name":"Neon Nights","primaryColor":{"r":255,"g":0,"b":128}}"#).unwrap();
        std::fs::write(a.join("topbg.bin"), vec![0x1fu8, 0x00].repeat(256 * 192)).unwrap();
        std::fs::create_dir_all(card.join("_pico/themes/material")).unwrap();
        let t = list(&card);
        assert_eq!(t.len(), 2);
        assert_eq!(t[1].name, "Neon Nights");
        assert!(t[1].custom && t[1].music);
        assert_eq!(t[1].color, [255, 0, 128]);
        let (w, h, px) = preview(&t[1]).unwrap();
        assert_eq!((w, h, &px[..4]), (128, 96, &[255u8, 0, 0, 255][..]));
        assert!(preview(&t[0]).is_none());
        set_current(&card, "neon").unwrap();
        assert_eq!(current(&card).as_deref(), Some("neon"));
        std::fs::remove_dir_all(&card).ok();
    }
}
