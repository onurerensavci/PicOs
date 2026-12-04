//! Data that ships inside PicoTools: Metacritic scores for DS games and the publisher
//! names behind the maker codes in ROM headers.

use std::collections::HashMap;
use std::sync::OnceLock;

const METACRITIC: &str = include_str!("../data/metacritic.tsv");
const MAKERS: &str = include_str!("../data/makers.tsv");

#[allow(dead_code)]
pub struct Score {
    pub score: u8,
    /// In the built-in ranking (not a tie-in or an older yearly sports game).
    pub ranked: bool,
    pub title: &'static str,
}

/// Metascores keyed by the first 3 characters of the game code.
pub fn scores() -> &'static HashMap<&'static str, Score> {
    static MAP: OnceLock<HashMap<&'static str, Score>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        for line in METACRITIC.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 4 {
                continue;
            }
            if let Ok(score) = f[1].parse() {
                m.insert(f[0], Score { score, ranked: f[2] == "r", title: f[3] });
            }
        }
        m
    })
}

pub fn score_of(code: Option<&str>) -> Option<&'static Score> {
    code.filter(|c| c.len() >= 3).and_then(|c| scores().get(&c[..3]))
}

/// The built-in ranked list: game codes (3 characters), best Metascore first.
pub fn builtin_rank() -> Vec<String> {
    METACRITIC
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 4 && f[2] == "r").then(|| f[0].to_string())
        })
        .collect()
}

/// Publisher name for a ROM header maker code, if known.
pub fn publisher(maker: Option<&str>) -> Option<&'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let map = MAP.get_or_init(|| {
        MAKERS
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t'))
            .collect()
    });
    maker.and_then(|m| map.get(m).copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_loads() {
        assert!(scores().len() > 400);
        assert_eq!(score_of(Some("YQUE")).map(|s| s.score), Some(92));
        assert_eq!(publisher(Some("01")), Some("Nintendo"));
        assert_eq!(publisher(Some("ZZ")), None);
        let rank = builtin_rank();
        assert!(rank.len() > 300);
        assert_eq!(rank[0], "YGX");
    }
}
