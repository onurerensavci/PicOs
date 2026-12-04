//! Cover download and conversion for Pico Launcher.
//!
//! The lookup order, GameTDB URL templates and the BMP conversion below are taken from
//! PicoCover by Scaletta (https://github.com/Scaletta/PicoCover), licensed under
//! CC BY-NC 4.0 (https://creativecommons.org/licenses/by-nc/4.0/).
//! Changes: merged into PicoTools, blocking client with a small fixed thread pool,
//! skips games that already have a cover unless `overwrite` is set.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result};
use color_quant::NeuQuant;
use image::imageops::{replace, resize, FilterType};
use image::{DynamicImage, ImageBuffer, Rgba};

use crate::sd::{cover_path, scan_roms, Rom};
use crate::util::{Log, Progress};

pub const DEFAULT_REGIONS: &[&str] = &["EN", "US", "JA", "EU", "FR", "DE", "IT", "ES", "NL", "PT"];
pub const URL_TEMPLATES: &[&str] = &[
    "https://art.gametdb.com/ds/cover/{region}/{id}.png",
    "https://art.gametdb.com/ds/cover/{region}/{id}.jpg",
];

#[derive(Default)]
pub struct CoverStats {
    pub saved: Vec<String>,
    pub not_found: Vec<String>,
    pub skipped: usize,
}

pub fn run(card: &Path, overwrite: bool, threads: usize, log: Log, progress: Progress) -> Result<CoverStats> {
    let roms = scan_roms(card, true);
    let out_dir = card.join("_pico").join("covers").join("nds");
    std::fs::create_dir_all(&out_dir).context("creating _pico/covers/nds")?;

    // one job per game code (several files may share a code)
    let mut seen = std::collections::HashSet::new();
    let mut jobs: Vec<Rom> = Vec::new();
    let mut stats = CoverStats::default();
    for r in roms {
        let Some(code) = r.code.clone() else { continue };
        if !seen.insert(code.clone()) {
            continue;
        }
        if !overwrite && cover_path(card, &code).exists() {
            stats.skipped += 1;
            continue;
        }
        jobs.push(r);
    }
    log(format!("{} games need a cover ({} already have one).", jobs.len(), stats.skipped));
    let total = jobs.len();
    progress(0, total);
    if jobs.is_empty() {
        return Ok(stats);
    }

    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("picotools/", env!("CARGO_PKG_VERSION"), " (+PicoCover)"))
        .timeout(Duration::from_secs(15))
        .build()?;
    let queue = Mutex::new(jobs);
    let result = Mutex::new(stats);
    let done = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, 8) {
            s.spawn(|| loop {
                let Some(rom) = queue.lock().unwrap().pop() else { break };
                let code = rom.code.clone().unwrap();
                let name = rom.file_name();
                match fetch_cover(&client, &code) {
                    Some(img) => match render_cover_bmp(img).and_then(|b| std::fs::write(cover_path(card, &code), b).map_err(Into::into)) {
                        Ok(()) => {
                            log(format!("  + {code}  {name}"));
                            result.lock().unwrap().saved.push(name);
                        }
                        Err(e) => {
                            log(format!("  ! {code}  {name}: {e}"));
                            result.lock().unwrap().not_found.push(name);
                        }
                    },
                    None => {
                        log(format!("  - {code}  {name}: no cover on GameTDB"));
                        result.lock().unwrap().not_found.push(name);
                    }
                }
                progress(done.fetch_add(1, Ordering::SeqCst) + 1, total);
            });
        }
    });
    let stats = result.into_inner().unwrap();
    log(format!("Covers saved: {}, not found: {}, already present: {}", stats.saved.len(), stats.not_found.len(), stats.skipped));
    log("Cover art from GameTDB (gametdb.com), converted with PicoCover's method by Scaletta.".into());
    Ok(stats)
}

fn fetch_cover(client: &reqwest::blocking::Client, code: &str) -> Option<DynamicImage> {
    for region in DEFAULT_REGIONS {
        for t in URL_TEMPLATES {
            let url = t.replace("{region}", region).replace("{id}", code);
            if let Ok(resp) = client.get(&url).send() {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes() {
                        if let Ok(img) = image::load_from_memory(&bytes) {
                            return Some(img);
                        }
                    }
                }
            }
        }
    }
    None
}

/// 106x96 Lanczos3 resize on a 128x96 black canvas, 256-colour NeuQuant palette, 8-bit BMP.
pub fn render_cover_bmp(image: DynamicImage) -> Result<Vec<u8>> {
    let source = image.to_rgba8();
    let resized = resize(&source, 106, 96, FilterType::Lanczos3);
    let mut canvas: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(128, 96, Rgba([0, 0, 0, 255]));
    replace(&mut canvas, &resized, 0, 0);
    let rgba: Vec<u8> = canvas.pixels().flat_map(|p| [p[0], p[1], p[2], p[3]]).collect();
    let q = NeuQuant::new(10, 256, &rgba);
    let palette = q.color_map_rgb();
    let indices: Vec<u8> = rgba.chunks(4).map(|c| q.index_of(c) as u8).collect();
    Ok(write_paletted_bmp(128, 96, &palette, &indices))
}

fn write_paletted_bmp(width: u32, height: u32, palette: &[u8], indices: &[u8]) -> Vec<u8> {
    let colors = palette.len() / 3;
    let row_pad = (4 - (width as usize % 4)) % 4;
    let row = width as usize + row_pad;
    let image_size = row * height as usize;
    let header = 14 + 40 + 256 * 4;
    let file_size = header + image_size;
    let mut d = Vec::with_capacity(file_size);
    d.extend_from_slice(b"BM");
    d.extend_from_slice(&(file_size as u32).to_le_bytes());
    d.extend_from_slice(&[0, 0, 0, 0]);
    d.extend_from_slice(&(header as u32).to_le_bytes());
    d.extend_from_slice(&40u32.to_le_bytes());
    d.extend_from_slice(&(width as i32).to_le_bytes());
    d.extend_from_slice(&(height as i32).to_le_bytes());
    d.extend_from_slice(&1u16.to_le_bytes());
    d.extend_from_slice(&8u16.to_le_bytes());
    d.extend_from_slice(&0u32.to_le_bytes());
    d.extend_from_slice(&(image_size as u32).to_le_bytes());
    d.extend_from_slice(&0i32.to_le_bytes());
    d.extend_from_slice(&0i32.to_le_bytes());
    d.extend_from_slice(&256u32.to_le_bytes());
    d.extend_from_slice(&0u32.to_le_bytes());
    for i in 0..256 {
        if i < colors {
            d.extend_from_slice(&[palette[i * 3 + 2], palette[i * 3 + 1], palette[i * 3], 0]);
        } else {
            d.extend_from_slice(&[0, 0, 0, 0]);
        }
    }
    for y in (0..height as usize).rev() {
        let s = y * width as usize;
        d.extend_from_slice(&indices[s..s + width as usize]);
        d.extend(std::iter::repeat_n(0u8, row_pad));
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bmp_has_pico_format() {
        let img = DynamicImage::ImageRgba8(ImageBuffer::from_fn(200, 180, |x, y| Rgba([(x % 255) as u8, (y % 255) as u8, 128, 255])));
        let b = render_cover_bmp(img).unwrap();
        assert_eq!(&b[..2], b"BM");
        assert_eq!(u32::from_le_bytes(b[18..22].try_into().unwrap()), 128);
        assert_eq!(u32::from_le_bytes(b[22..26].try_into().unwrap()), 96);
        assert_eq!(u16::from_le_bytes(b[28..30].try_into().unwrap()), 8);
        assert_eq!(b.len(), 14 + 40 + 1024 + 128 * 96);
    }
}
