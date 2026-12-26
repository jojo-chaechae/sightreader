//! The graded catalogue written by scripts/build_library.py.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::store::Record;

#[derive(Clone, Debug, Deserialize)]
pub struct Piece {
    pub id: String,
    pub title: String,
    pub composer: String,
    pub level: u8,
    pub hands: u8,
    pub bars: u32,
    pub time: String,
    pub fifths: i8,
    pub mode: String,
    pub rating: f32,
    pub ratings: u32,
}

impl Piece {
    pub fn key(&self) -> String {
        const MAJOR: [&str; 15] = [
            "C♭", "G♭", "D♭", "A♭", "E♭", "B♭", "F", "C", "G", "D", "A", "E", "B", "F♯", "C♯",
        ];
        const MINOR: [&str; 15] = [
            "A♭", "E♭", "B♭", "F", "C", "G", "D", "A", "E", "B", "F♯", "C♯", "G♯", "D♯", "A♯",
        ];
        let index = (i16::from(self.fifths) + 7).clamp(0, 14) as usize;
        let (names, mode) = if self.mode == "minor" {
            (MINOR, "minor")
        } else {
            (MAJOR, "major")
        };
        format!("{} {mode}", names[index])
    }

    pub fn meter(&self) -> (u32, u32) {
        let mut parts = self.time.split('/').map(|p| p.parse().unwrap_or(4));
        (parts.next().unwrap_or(4), parts.next().unwrap_or(4))
    }
}

pub fn load(data: &Path) -> Result<Vec<Piece>, String> {
    let path = data.join("library/index.json");
    let text = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&text).map_err(|e| format!("{}: {e}", path.display()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Rating,
    Shortest,
    Random,
}

impl Sort {
    pub const ALL: [Self; 3] = [Self::Rating, Self::Shortest, Self::Random];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rating => "Best rated",
            Self::Shortest => "Shortest",
            Self::Random => "Shuffled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filters {
    pub search: String,
    /// 0 means any.
    pub level: u8,
    /// 0 means any.
    pub hands: u8,
    pub max_fifths: u8,
    /// Empty means any.
    pub time: String,
    pub max_bars: u32,
    pub sort: Sort,
    pub unplayed: bool,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            search: String::new(),
            level: 2,
            hands: 2,
            max_fifths: 7,
            time: String::new(),
            max_bars: 80,
            sort: Sort::Rating,
            unplayed: true,
        }
    }
}

/// Indices of the matching pieces, in the order they should be listed.
pub fn filter(
    pieces: &[Piece],
    filters: &Filters,
    history: &HashMap<String, Record>,
    seed: u64,
) -> Vec<usize> {
    let search = filters.search.to_lowercase();
    let words: Vec<&str> = search.split_whitespace().collect();
    let mut matches: Vec<usize> = (0..pieces.len())
        .filter(|&i| {
            let p = &pieces[i];
            (filters.level == 0 || p.level == filters.level)
                && (filters.hands == 0 || p.hands == filters.hands)
                && p.fifths.unsigned_abs() <= filters.max_fifths
                && (filters.time.is_empty() || p.time == filters.time)
                && p.bars <= filters.max_bars
                && (!filters.unplayed || !history.contains_key(&p.id))
                && (words.is_empty() || {
                    let text = format!("{} {}", p.title, p.composer).to_lowercase();
                    words.iter().all(|w| text.contains(w))
                })
        })
        .collect();
    let rank = |p: &Piece| if p.ratings > 0 { p.rating } else { 0.0 };
    match filters.sort {
        Sort::Rating => matches.sort_by(|&a, &b| {
            let (a, b) = (&pieces[a], &pieces[b]);
            rank(b).total_cmp(&rank(a)).then(b.ratings.cmp(&a.ratings))
        }),
        Sort::Shortest => matches.sort_by_key(|&i| pieces[i].bars),
        // A multiplicative hash: a different but stable order for every seed.
        Sort::Random => {
            matches.sort_by_key(|&i| (i as u64 ^ seed).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        }
    }
    matches
}
