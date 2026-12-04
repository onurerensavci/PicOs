//! GitHub releases: the latest release of a repository and its downloads.

use std::io::Read;

use anyhow::{bail, Context, Result};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn title(&self) -> String {
        self.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| self.tag_name.clone())
    }
    pub fn date(&self) -> String {
        self.published_at.as_deref().map(|d| d.chars().take(10).collect()).unwrap_or_default()
    }
}

fn client() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(concat!("PicoTools/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(60))
        .build()?)
}

/// Latest published (non-draft, non-prerelease) release of `owner/repo`.
pub fn latest_release(repo: &str) -> Result<Release> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = client()?.get(&url).header("Accept", "application/vnd.github+json").send().with_context(|| format!("contacting GitHub ({repo})"))?;
    match resp.status().as_u16() {
        200 => Ok(serde_json::from_slice(&resp.bytes()?)?),
        404 => bail!("{repo} has no releases yet"),
        403 | 429 => {
            let msg = resp.text().unwrap_or_default();
            if msg.contains("rate limit") {
                bail!("GitHub is rate limiting this computer; try again in an hour");
            }
            bail!("GitHub refused the request for {repo}: {}", msg.chars().take(200).collect::<String>())
        }
        s => bail!("GitHub answered {s} for {repo}"),
    }
}

/// Downloads a file, reporting progress as (bytes done, bytes total).
pub fn download(url: &str, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<Vec<u8>> {
    let mut resp = client()?.get(url).send().with_context(|| format!("downloading {url}"))?;
    if !resp.status().is_success() {
        bail!("download failed ({}): {url}", resp.status());
    }
    let total = resp.content_length().unwrap_or(0) as usize;
    let mut out = Vec::with_capacity(total);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = resp.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        progress(out.len() / 1024, total / 1024);
    }
    Ok(out)
}

/// Compares dotted version numbers ("v0.3.1", "0.3.0"): true when `remote` is newer.
pub fn is_newer(remote: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.trim_start_matches(|c: char| !c.is_ascii_digit())
            .split(|c: char| c == '.' || c == '-' || c == '+')
            .map_while(|p| p.parse().ok())
            .collect()
    }
    let (r, c) = (parts(remote), parts(current));
    for i in 0..r.len().max(c.len()) {
        let (a, b) = (r.get(i).copied().unwrap_or(0), c.get(i).copied().unwrap_or(0));
        if a != b {
            return a > b;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn versions() {
        assert!(is_newer("v0.3.1", "0.3.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("v0.2.9", "0.3.0"));
    }
}
