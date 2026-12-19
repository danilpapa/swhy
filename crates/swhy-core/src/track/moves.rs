//! E5 changed-symbol index shared by all lookups on one parent edge.
use std::{cell::OnceCell, collections::HashMap};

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
    pub(super) symbols: Vec<ParsedSymbol>,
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

fn compatible(s: &ParsedSymbol, current: &ParsedSymbol) -> bool {
    s.snapshot.path != current.snapshot.path
        && s.snapshot.kind == current.snapshot.kind
        && s.snapshot.lang == current.snapshot.lang
        && s.decl_only == current.decl_only
}

fn band_keys(symbol: &ParsedSymbol) -> impl Iterator<Item = (usize, [u64; ROWS])> + use<> {
    let signature = minhash(symbol);
    (0..BANDS).map(move |band| {
        (
            band,
            signature[band * ROWS..(band + 1) * ROWS]
                .try_into()
                .expect("four rows"),
        )
    })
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
    fn bands(&self) -> &LshBands {
        self.bands.get_or_init(|| {
            let mut bands: HashMap<_, Vec<_>> = HashMap::new();
            for (i, symbol) in self.symbols.iter().enumerate() {
                if symbol.body_text.is_empty() {
                    continue;
                }
                for key in band_keys(symbol) {
                    bands.entry(key).or_default().push(i);
                }
            }
            bands
        })
    }

    // One representative per bucket in the reverse (file-level) pass. Looking
    // at every member for every source symbol would be quadratic for common
    // bodies, local names or overlapping LSH bands. The primary query below
    // still evaluates all candidates. Probe callback is used by regression tests.
    fn destination(
        &self,
        source: &ParsedSymbol,
        threshold: f64,
        mut probe: impl FnMut(usize),
    ) -> Option<usize> {
        let mut first = |bucket: Option<&Vec<usize>>| {
            let &id = bucket?.first()?;
            probe(id);
            compatible(&self.symbols[id], source).then_some(id)
        };
        let key = first(self.keys.get(&source.snapshot.key));
        if let Some(id) = key
            && self.symbols[id].snapshot.body_hash == source.snapshot.body_hash
        {
            return Some(id);
        }
        if !source.body_text.is_empty()
            && let Some(id) = first(self.bodies.get(&source.snapshot.body_hash))
        {
            return Some(id);
        }
        if key.is_some() || source.body_text.is_empty() {
            return key;
        }
        let mut candidates = Vec::with_capacity(BANDS + 1);
        candidates.extend(first(self.local_keys.get(local_key(source))));
        let bands = self.bands();
        for band in band_keys(source) {
            candidates.extend(first(bands.get(&band)));
        }
        candidates.sort_unstable();
        candidates.dedup();
        super::symbol::best_match(
            candidates.into_iter().map(|id| (id, &self.symbols[id])),
            source,
            threshold,
        )
    }

    pub(super) fn destinations<'a>(
        &self,
        old: impl Iterator<Item = &'a ParsedSymbol>,
        threshold: f64,
    ) -> Vec<String> {
        let mut selected = vec![false; self.symbols.len()];
        for symbol in old {
            if let Some(id) = self.destination(symbol, threshold, |_| {}) {
                selected[id] = true;
            }
        }
        // Keep deterministic diff order without sorting the whole result.
        let mut paths = Vec::new();
        for (s, matched) in self.symbols.iter().zip(selected) {
            if matched && paths.last() != Some(&s.snapshot.path) {
                paths.push(s.snapshot.path.clone());
            }
        }
        paths
    }

    pub fn find(&self, current: &ParsedSymbol, threshold: f64) -> Option<ParsedSymbol> {
        let compatible = |s: &&ParsedSymbol| compatible(s, current);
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
        let bands = self.bands();
        // A container change changes SymbolKey, but preserves the local
        // signature. Short or edited bodies may share no token trigram and
        // therefore no LSH band. Retrieve these candidates independently;
        // they still have to pass the same Jaro-Winkler threshold below.
        let mut ids = vec![false; self.symbols.len()];
        let mut mark = |bucket: Option<&Vec<usize>>| {
            if let Some(bucket) = bucket {
                for &i in bucket {
                    ids[i] = true;
                }
            }
        };
        mark(self.local_keys.get(local_key(current)));
        for band in band_keys(current) {
            mark(bands.get(&band));
        }
        super::symbol::choose(
            self.symbols
                .iter()
                .zip(ids)
                .filter_map(|(s, hit)| hit.then_some(s))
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
    fn split_with_duplicate_bodies_has_linear_probe_count() {
        let template = parse_source("All.swift", b"func first() { print(1) }")
            .symbols
            .remove(0);
        let mut old = Vec::new();
        let mut new = Vec::new();
        for i in 0..2048 {
            let mut symbol = template.clone();
            symbol.snapshot.key = SymbolKey(format!("swift:<global>.item{i}()"));
            old.push(symbol.clone());
            symbol.snapshot.path = format!("File{i}.swift");
            new.push(symbol);
        }
        let index = SymbolIndex::new(new);
        let mut probes = 0;
        for (i, symbol) in old.iter().enumerate() {
            let id = index.destination(symbol, 0.9, |_| probes += 1).unwrap();
            assert_eq!(id, i);
        }
        assert_eq!(probes, old.len());
        assert_eq!(index.destinations(old.iter(), 0.9).len(), old.len());
    }

    #[test]
    fn split_fuzzy_search_bounds_overlapping_bands() {
        let source = (0..60).map(|i| format!("print({i})\n")).collect::<String>();
        let old = parse_source("Old.swift", format!("func a() {{ {source} }}").as_bytes())
            .symbols
            .remove(0);
        let mut new = parse_source(
            "First.swift",
            format!(
                "func b() {{ {} }}",
                source.replace("print(23)", "print(42)")
            )
            .as_bytes(),
        )
        .symbols
        .remove(0);
        let index = SymbolIndex::new(
            (0..1024)
                .map(|i| {
                    new.snapshot.path = format!("File{i}.swift");
                    new.clone()
                })
                .collect(),
        );
        let mut probes = 0;
        let found = index.destination(&old, 0.9, |_| probes += 1);
        assert!(probes <= BANDS + 2);
        assert_eq!(found, Some(0));
    }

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
