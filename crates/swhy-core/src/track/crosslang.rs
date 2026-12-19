//! E9: compare Swift introductions with Objective-C methods.
mod names;
mod words;
use crate::{
    model::{Confidence, Skeleton, SymbolKind},
    parse::ParsedSymbol,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Names,
    Skeleton,
    Combined,
}

#[derive(Clone, Copy, Debug)]
pub struct Weights {
    pub features: [f64; 5],
    pub threshold: f64,
}
impl Default for Weights {
    fn default() -> Self {
        Self {
            features: [0.25, 0.20, 0.40, 0.10, 0.05],
            threshold: 0.4,
        }
    }
}

fn similarity(a: &Skeleton, b: &Skeleton, weights: Weights) -> f64 {
    let selectors: BTreeSet<_> = b
        .selectors
        .iter()
        .map(|sel| {
            if sel.contains('(') {
                return sel.clone();
            }
            let variants = names::predict(sel, "", false, "");
            variants
                .intersection(&a.selectors)
                .next()
                .cloned()
                .unwrap_or_else(|| sel.clone())
        })
        .collect();
    let jaccard = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
        a.intersection(b).count() as f64 / a.union(b).count().max(1) as f64
    };
    let literals = |s: &Skeleton| {
        s.string_literals
            .iter()
            .map(|x| format!("s{x}"))
            .chain(s.numbers.iter().map(|x| format!("n{x}")))
            .collect::<BTreeSet<_>>()
    };
    let dot = |a: &Skeleton, b: &Skeleton| {
        a.words
            .iter()
            .map(|(k, n)| f64::from(*n) * f64::from(*b.words.get(k).unwrap_or(&0)))
            .sum::<f64>()
    };
    let cosine = dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1.0);
    [
        jaccard(&a.selectors, &selectors),
        jaccard(&literals(a), &literals(b)),
        cosine,
        jaccard(&a.types, &b.types),
        f64::from(a.param_count == b.param_count),
    ]
    .iter()
    .zip(weights.features)
    .map(|(s, w)| s * w)
    .sum()
}

fn same_class(class: &str, old: &str) -> bool {
    old == class
        || old.strip_suffix(class).is_some_and(|p| {
            (2..=3).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_uppercase())
        })
}

fn method(s: &ParsedSymbol) -> Option<(&str, &str)> {
    s.base_key.split_once(':')?.1.rsplit_once('.')
}

/// Index in the supplied candidate slice. Ambiguity is a reason to abstain.
pub fn select(
    swift: &ParsedSymbol,
    nsobject: bool,
    objc: &[ParsedSymbol],
    mode: Mode,
    weights: Weights,
) -> Option<(usize, Confidence)> {
    let (class, name) = method(swift)?;
    let signature = swift.declaration.split('{').next()?;
    let explicit = signature
        .split_once("@objc(")
        .and_then(|(_, s)| s.split_once(')'))
        .map(|(sel, _)| sel.trim());
    let inferred = (nsobject || signature.contains("@objc")).then(|| {
        names::reverse(
            name,
            signature.contains("throws"),
            signature.contains("async"),
        )
    });
    let static_method = signature
        .split_whitespace()
        .any(|w| matches!(w, "static" | "class"));
    let mut ranked = Vec::new();
    for (i, candidate) in objc.iter().enumerate() {
        if candidate.snapshot.kind != SymbolKind::ObjCMethod {
            continue;
        }
        let Some((old, signed)) = method(candidate) else {
            continue;
        };
        let Some(selector) = signed.get(1..) else {
            continue;
        };
        let is_class = signed.starts_with('+');
        if is_class != static_method && swift.snapshot.kind != SymbolKind::Init {
            continue;
        }
        let same = same_class(class, old);
        let bonus = if same { 0.1 } else { 0.0 };
        let score = if mode == Mode::Names {
            0.0
        } else {
            similarity(
                &swift.snapshot.skeleton,
                &candidate.snapshot.skeleton,
                weights,
            ) + bonus
        };
        let decl = candidate.declaration.split('{').next().unwrap_or_default();
        let factory = is_class
            && decl
                .split(')')
                .next()
                .is_some_and(|ret| ret.contains("instancetype") || ret.contains(old));
        let exact = explicit.or(inferred.as_deref()) == Some(selector)
            || name.strip_suffix("()") == Some(selector);
        let predicted = names::predict(selector, old, factory, decl).contains(name);
        let (rank, confidence) = if mode != Mode::Skeleton && explicit == Some(selector) {
            (5.0 + bonus + score, Confidence::High)
        } else if mode != Mode::Skeleton && (exact || predicted) && same {
            (if exact { 4.0 } else { 3.0 } + score, Confidence::High)
        } else if mode != Mode::Skeleton
            && exact
            && (inferred.as_deref() == Some(selector) || score >= weights.threshold)
        {
            (2.5 + score, Confidence::High)
        } else if mode != Mode::Names {
            if mode == Mode::Combined && predicted && score >= weights.threshold {
                (1.5 + score, Confidence::Medium)
            } else {
                (score, Confidence::Low)
            }
        } else {
            continue;
        };
        ranked.push((rank, i, confidence));
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let &(best, i, confidence) = ranked.first()?;
    if confidence == Confidence::Low && best < weights.threshold {
        return None;
    }
    if ranked
        .get(1)
        .is_some_and(|second| best - second.0 + 1e-10 < 0.1)
    {
        return None;
    }
    Some((i, confidence))
}

mod candidates;
pub(super) mod generated;

pub fn is_nsobject(swift: &ParsedSymbol, file: &crate::parse::ParsedFile) -> bool {
    let class = swift.base_key.rsplit_once('.').map(|x| x.0);
    file.symbols
        .iter()
        .any(|s| Some(s.base_key.as_str()) == class && s.signature_text.contains("NSObject"))
}
