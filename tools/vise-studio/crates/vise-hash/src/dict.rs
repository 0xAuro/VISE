//! Two-way name dictionary keyed by JOAAT-32, FNV-64, and Murmur3-64.

use std::collections::HashMap;
use std::path::Path;

use vise_studio_api::{StudioError, StudioResult};

use crate::hash64::{hash64_ascii_lower, murmur3_x64_128_low64};
use crate::joaat::{format_hash32, joaat32};

/// Names indexed under every hash the studio resolves.
#[derive(Debug, Clone, Default)]
pub struct NameDict {
    by32: HashMap<u32, String>,
    by64: HashMap<u64, String>,
}

impl NameDict {
    pub fn new() -> Self {
        Self::default()
    }

    /// Index `name` under JOAAT-32, FNV-1a 64 (ASCII lower), and Murmur3 low-64.
    pub fn insert_name(&mut self, name: &str) {
        let owned = name.to_string();
        self.by32.insert(joaat32(name), owned.clone());
        self.by64.insert(hash64_ascii_lower(name), owned.clone());
        self.by64.insert(murmur3_x64_128_low64(name), owned);
    }

    /// Load `hash\\tname` rows or a single column of plain names.
    ///
    /// Blank lines and lines whose first non-whitespace character is `#` are skipped.
    /// A parsed 32-bit hash column is stored even when it differs from JOAAT(`name`).
    /// Returns how many names were accepted.
    pub fn load_tsv_str(&mut self, tsv: &str) -> usize {
        let mut count = 0usize;
        for raw in tsv.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (hash_col, name) = match line.split_once('\t') {
                Some((hash, name)) => (Some(hash.trim()), name.trim()),
                None => (None, line),
            };
            if name.is_empty() {
                continue;
            }
            if let Some(token) = hash_col {
                if let Some(hash) = parse_hash32(token) {
                    self.by32.insert(hash, name.to_string());
                }
            }
            self.insert_name(name);
            count += 1;
        }
        count
    }

    pub fn load_tsv_file(&mut self, path: &Path) -> StudioResult<usize> {
        let text = std::fs::read_to_string(path).map_err(|err| {
            StudioError::io(err.to_string()).with_path(path.display().to_string())
        })?;
        Ok(self.load_tsv_str(&text))
    }

    pub fn resolve32(&self, hash: u32) -> Option<&str> {
        self.by32.get(&hash).map(String::as_str)
    }

    pub fn resolve64(&self, hash: u64) -> Option<&str> {
        self.by64.get(&hash).map(String::as_str)
    }

    /// Rank matches: exact name, then prefix, then hex-hash, then substring.
    ///
    /// Name compares are ASCII case-insensitive. Hex match accepts `0x` plus
    /// eight digits, an 8-digit hex token, or a substring of `0xXXXXXXXX`.
    pub fn search(&self, query: &str, limit: usize) -> Vec<(u32, &str)> {
        if limit == 0 || query.is_empty() {
            return Vec::new();
        }
        let needle = query.trim();
        if needle.is_empty() {
            return Vec::new();
        }
        let needle_lower = needle.to_ascii_lowercase();
        let hash_query = parse_hash32(needle);

        // name -> (rank, hash to show). Exact hash queries keep the key that matched.
        let mut best: HashMap<&str, (u8, u32)> = HashMap::new();
        for (&hash, name) in &self.by32 {
            let name_lower = name.to_ascii_lowercase();
            let formatted_lower = format_hash32(hash).to_ascii_lowercase();
            let hash_hit = hash_query == Some(hash) || formatted_lower.contains(&needle_lower);
            let rank = if name_lower == needle_lower {
                0u8
            } else if name_lower.starts_with(&needle_lower) {
                1
            } else if hash_hit {
                2
            } else if name_lower.contains(&needle_lower) {
                3
            } else {
                continue;
            };
            let canonical = joaat32(name);
            let canonical_stored = self
                .by32
                .get(&canonical)
                .is_some_and(|stored| stored == name);
            let shown = if hash_query == Some(hash) {
                hash
            } else if canonical_stored {
                canonical
            } else {
                hash
            };
            let replace = match best.get(name.as_str()) {
                None => true,
                Some((prev_rank, prev_hash)) => {
                    rank < *prev_rank
                        || (rank == *prev_rank && hash_query == Some(hash) && *prev_hash != hash)
                }
            };
            if replace {
                best.insert(name.as_str(), (rank, shown));
            }
        }
        let mut ranked: Vec<(u8, u32, &str)> = best
            .into_iter()
            .map(|(name, (rank, hash))| (rank, hash, name))
            .collect();
        ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(b.2)).then_with(|| a.1.cmp(&b.1)));
        ranked.truncate(limit);
        ranked.into_iter().map(|(_, hash, name)| (hash, name)).collect()
    }
}

fn parse_hash32(token: &str) -> Option<u32> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    let hex = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"));
    if let Some(body) = hex {
        return u32::from_str_radix(body, 16).ok();
    }
    if token.chars().all(|c| c.is_ascii_hexdigit()) && token.chars().any(|c| c.is_ascii_alphabetic())
    {
        return u32::from_str_radix(token, 16).ok();
    }
    if token.len() == 8 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        return u32::from_str_radix(token, 16).ok();
    }
    token.parse::<u32>().ok()
}
