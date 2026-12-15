//! E5 changed-symbol index shared by all lookups on one parent edge.
use std::{
    cell::OnceCell,
    collections::{BTreeSet, HashMap},
};

use crate::{
    model::SymbolKey,
    parse::{ParsedSymbol, canon},
};

/// The E5 index parameters referenced by E4 (docs/TZ.md).
const PERMUTATIONS: usize = 64;
const BANDS: usize = 16;
const ROWS: usize = 4;

type LshBands = HashMap<(usize, [u64; ROWS]), Vec<usize>>;

/// Exact keys, exact bodies, and MinHash/LSH of canonical token 3-grams.
/// Built only on request, from the changed files of a single parent edge.
pub struct SymbolIndex {
    symbols: Vec<ParsedSymbol>,
    keys: HashMap<SymbolKey, Vec<usize>>,
    bodies: HashMap<[u8; 32], Vec<usize>>,
    local_keys: HashMap<String, Vec<usize>>,
    bands: OnceCell<LshBands>,
}

fn local_key(symbol: &ParsedSymbol) -> &str {
    symbol
        .base_key
        .rsplit_once('.')
        .map_or(&symbol.base_key, |(_, local)| local)
}

fn permutation(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn minhash(symbol: &ParsedSymbol) -> [u64; PERMUTATIONS] {
    let src = symbol.body_text.as_bytes();
    let lexical = canon::tokens(symbol.snapshot.lang, src, 0..src.len());
    let tokens: Vec<_> = lexical.iter().map(|t| t.text(src)).collect();
    let mut signature = [u64::MAX; PERMUTATIONS];
    // Bodies shorter than three tokens use the whole token sequence.
    for gram in tokens.windows(tokens.len().clamp(1, 3)) {
        let mut hash = blake3::Hasher::new();
        for token in gram {
            hash.update(&(token.len() as u64).to_le_bytes());
            hash.update(token.as_bytes());
        }
        let value = u64::from_le_bytes(
            hash.finalize().as_bytes()[..8]
                .try_into()
                .expect("eight bytes"),
        );
        for (i, minimum) in signature.iter_mut().enumerate() {
            let salt = permutation((i as u64).wrapping_add(0x9e37_79b9_7f4a_7c15));
            *minimum = (*minimum).min(permutation(value ^ salt));
        }
    }
    signature
}

impl SymbolIndex {
    pub fn new(symbols: Vec<ParsedSymbol>) -> Self {
        let mut index = Self {
            symbols,
            keys: HashMap::new(),
            bodies: HashMap::new(),
            local_keys: HashMap::new(),
            bands: OnceCell::new(),
        };
        for (i, symbol) in index.symbols.iter().enumerate() {
            index
                .local_keys
                .entry(local_key(symbol).to_owned())
                .or_default()
                .push(i);
            index
                .keys
                .entry(symbol.snapshot.key.clone())
                .or_default()
                .push(i);
            index
                .bodies
                .entry(symbol.snapshot.body_hash)
                .or_default()
                .push(i);
        }
        index
    }
    pub fn find(&self, current: &ParsedSymbol, threshold: f64) -> Option<ParsedSymbol> {
        let compatible = |s: &&ParsedSymbol| {
            s.snapshot.path != current.snapshot.path
                && s.snapshot.kind == current.snapshot.kind
                && s.snapshot.lang == current.snapshot.lang
                && s.decl_only == current.decl_only
        };
        if !current.body_text.is_empty()
            && let Some(ids) = self.bodies.get(&current.snapshot.body_hash)
            && let Some(old) = ids
                .iter()
                .map(|i| &self.symbols[*i])
                .filter(compatible)
                .max_by_key(|s| s.snapshot.key == current.snapshot.key)
        {
            return Some(old.clone());
        }
        if let Some(ids) = self.keys.get(&current.snapshot.key)
            && let Some(old) = ids.iter().map(|i| &self.symbols[*i]).find(compatible)
        {
            return Some(old.clone());
        }
        // Exact keys and bodies need no MinHash signatures. Build LSH only
        // for the first fuzzy lookup, once per parent edge in this request.
        let bands = self.bands.get_or_init(|| {
            let mut bands: HashMap<_, Vec<_>> = HashMap::new();
            for (i, symbol) in self.symbols.iter().enumerate() {
                if symbol.body_text.is_empty() {
                    continue;
                }
                let signature = minhash(symbol);
                for band in 0..BANDS {
                    let rows: [u64; ROWS] = signature[band * ROWS..(band + 1) * ROWS]
                        .try_into()
                        .expect("four rows");
                    bands.entry((band, rows)).or_default().push(i);
                }
            }
            bands
        });
        let signature = minhash(current);
        // A container change changes SymbolKey, but preserves the local
        // signature. Short or edited bodies may share no token trigram and
        // therefore no LSH band. Retrieve these candidates independently;
        // they still have to pass the same Jaro-Winkler threshold below.
        let mut ids = BTreeSet::new();
        if let Some(local) = self.local_keys.get(local_key(current)) {
            ids.extend(local);
        }
        for band in 0..BANDS {
            let rows = signature[band * ROWS..(band + 1) * ROWS]
                .try_into()
                .expect("four rows");
            if let Some(found) = bands.get(&(band, rows)) {
                ids.extend(found);
            }
        }
        super::symbol::choose(
            ids.into_iter()
                .map(|i: &usize| &self.symbols[*i])
                .filter(compatible),
            current,
            threshold,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_source;

    #[test]
    fn local_signature_candidates_still_require_the_body_threshold() {
        let old = parse_source(
            "Old.swift",
            b"class Old { func share(_ value: Int) { sender.send(value) } }",
        )
        .symbols
        .into_iter()
        .find(|s| s.snapshot.kind == crate::model::SymbolKind::Method)
        .unwrap();
        let current = parse_source(
            "New.swift",
            b"class New { func share(_ item: Int) { presenter.show(item) } }",
        )
        .symbols
        .into_iter()
        .find(|s| s.snapshot.kind == crate::model::SymbolKind::Method)
        .unwrap();
        let a = old.body_text.split_whitespace().collect::<String>();
        let b = current.body_text.split_whitespace().collect::<String>();
        let similarity = strsim::jaro_winkler(&a, &b);
        assert!((0.50..0.95).contains(&similarity));
        let index = SymbolIndex::new(vec![old.clone()]);
        assert_eq!(index.find(&current, similarity), Some(old));
        assert_eq!(index.find(&current, similarity + 0.000001), None);
    }

    #[test]
    fn index_finds_exact_key_body_and_lsh_candidate_with_a_changed_body() {
        let body = (0..50)
            .map(|i| format!("step{i}({i})\n"))
            .collect::<String>();
        let old = parse_source(
            "Old.swift",
            format!("func oldName() {{ {body} }}").as_bytes(),
        )
        .symbols
        .remove(0);
        let exact = parse_source("New.swift", b"func oldName() { other() }")
            .symbols
            .remove(0);
        let renamed = parse_source(
            "New.swift",
            format!("func newName() {{ {body} }}").as_bytes(),
        )
        .symbols
        .remove(0);
        let changed = parse_source(
            "New.swift",
            format!(
                "func newName() {{ {} }}",
                body.replace("step20(20)", "changed20(20)")
            )
            .as_bytes(),
        )
        .symbols
        .remove(0);
        let index = SymbolIndex::new(vec![old.clone()]);
        assert_eq!(index.find(&exact, 0.95), Some(old.clone()));
        assert_eq!(index.find(&renamed, 0.95), Some(old.clone()));
        assert_eq!(index.find(&changed, 0.90), Some(old));
        let unrelated = parse_source("New.swift", b"func newName() { unrelated() }")
            .symbols
            .remove(0);
        assert_eq!(index.find(&unrelated, 0.50), None);
    }
}
