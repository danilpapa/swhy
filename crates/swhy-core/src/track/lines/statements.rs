//! E2 anchors are in preorder. Match leaves globally before joining their parents.
use crate::{
    model::{
        ChangeClass::{self, *},
        Lang, PathStep,
    },
    parse::{
        ParsedSymbol, StatementAnchor,
        canon::{self, TokenKind},
    },
};
use std::collections::BTreeMap;

fn words(lang: Lang, s: &str) -> Vec<(TokenKind, &str)> {
    canon::tokens(lang, s.as_bytes(), 0..s.len())
        .iter()
        .map(|t| (t.kind, t.text(s.as_bytes())))
        .collect()
}

struct Statement<'a> {
    source: &'a StatementAnchor,
    path: &'a [PathStep],
    tokens: Vec<(TokenKind, &'a str)>,
    kind: &'a str,
    descendants: std::ops::Range<usize>,
}
impl<'a> Statement<'a> {
    fn parse(symbol: &'a ParsedSymbol) -> Vec<Self> {
        let all = &symbol.anchors;
        all.iter()
            .enumerate()
            .map(|(i, source)| {
                let path = &source.anchor.tree_path;
                let count = all[i + 1..]
                    .iter()
                    .take_while(|s| s.anchor.tree_path.starts_with(path))
                    .count();
                let tokens = words(symbol.snapshot.lang, &source.anchor.raw_text);
                let kind = match tokens.first().map(|t| t.1).unwrap_or("") {
                    k @ ("if" | "guard" | "for" | "while" | "switch" | "do" | "defer"
                    | "repeat" | "return" | "let" | "var" | "throw") => k,
                    _ if count > 0 => "closure",
                    _ => "expression",
                };
                Self {
                    source,
                    path,
                    tokens,
                    kind,
                    descendants: i + 1..i + 1 + count,
                }
            })
            .collect()
    }
    fn index(&self) -> u32 {
        if let Some(PathStep::Stmt(n)) = self.path.last() {
            *n
        } else {
            0
        }
    }
    fn distance(&self, other: &Self) -> (usize, usize, u32) {
        (
            strsim::levenshtein(&self.source.anchor.raw_text, &other.source.anchor.raw_text),
            self.path.len().abs_diff(other.path.len()),
            self.index().abs_diff(other.index()),
        )
    }
}

type Names<'a> = BTreeMap<&'a str, &'a str>;
fn replacements<'a>(a: &Statement<'a>, b: &Statement<'a>, names: &Names<'a>) -> Option<Names<'a>> {
    if a.tokens.len() != b.tokens.len() || a.kind != b.kind {
        return None;
    }
    let mut changes = Names::new();
    for (&(kind, x), &(other, y)) in a.tokens.iter().zip(&b.tokens) {
        if kind != other {
            return None;
        }
        if x == y {
            continue;
        }
        if !matches!(
            kind,
            TokenKind::Ident | TokenKind::Number | TokenKind::Char | TokenKind::Str
        ) || names.get(x).is_some_and(|v| *v != y)
            || changes.insert(x, y).is_some_and(|v| v != y)
            || names
                .iter()
                .chain(&changes)
                .any(|(&k, &v)| k != x && v == y)
        {
            return None;
        }
    }
    Some(changes)
}

fn migration(a: &Statement<'_>, b: &Statement<'_>) -> bool {
    let x = a
        .source
        .anchor
        .raw_text
        .split_whitespace()
        .collect::<String>();
    let y = b
        .source
        .anchor
        .raw_text
        .split_whitespace()
        .collect::<String>();
    let matches = |x: &str, y: &str| {
        if let (Some((cond, _)), Some((check, _))) = (
            x.strip_prefix("iflet").and_then(|s| s.split_once('{')),
            y.strip_prefix("guardlet")
                .and_then(|s| s.split_once("else{")),
        ) {
            return cond == check;
        }
        if a.kind == "for" || b.kind == "for" {
            if let Some((_, seq)) = x.strip_prefix("for").and_then(|s| s.split_once("in")) {
                let seq = seq.split('{').next().unwrap_or("");
                return [".forEach", ".map"]
                    .iter()
                    .any(|m| y.contains(&format!("{seq}{m}")));
            }
        }
        if let Some((value, _)) = y.strip_prefix("switch").and_then(|s| s.split_once('{')) {
            return x.starts_with("if") && !value.is_empty() && x.contains(value);
        }
        if x.contains('{') && y.contains("await") {
            let callee = x.split(['(', '{']).next().unwrap_or("");
            return !callee.is_empty() && y.contains(callee);
        }
        false
    };
    matches(&x, &y) || matches(&y, &x)
}

fn match_anchors(old: &ParsedSymbol, new: &ParsedSymbol, links: &mut [Option<(u32, ChangeClass)>]) {
    let a = Statement::parse(old);
    let b = Statement::parse(new);
    let mut pairs = vec![None; b.len()];
    let mut taken = vec![false; a.len()];
    let mut names = Names::new();
    let class = crate::classify::symbols(old, new).class;
    // Each pass reserves its winners before the next, less exact pass.
    for exact in [true, false] {
        for (j, t) in b.iter().enumerate() {
            if pairs[j].is_some() || !t.descendants.is_empty() {
                continue;
            }
            let candidate = a
                .iter()
                .enumerate()
                .filter(|(i, s)| !taken[*i] && s.descendants.is_empty())
                .filter(|(_, s)| {
                    if exact {
                        s.kind == t.kind && s.source.anchor.canon_hash == t.source.anchor.canon_hash
                    } else {
                        replacements(s, t, &names).is_some()
                    }
                })
                .min_by_key(|(_, s)| s.distance(t));
            if let Some((i, s)) = candidate {
                if !exact {
                    names.extend(replacements(s, t, &names).unwrap());
                }
                let c = if !exact {
                    class
                } else if s.path != t.path {
                    Refactoring
                } else {
                    FormatOnly
                };
                taken[i] = true;
                pairs[j] = Some((i, c));
            }
        }
    }
    for (j, t) in b.iter().enumerate().rev() {
        if pairs[j].is_some() {
            continue;
        }
        let candidate = a
            .iter()
            .enumerate()
            .filter(|(i, _)| !taken[*i])
            .filter_map(|(i, s)| {
                let moved = old.snapshot.lang == Lang::Swift && migration(s, t);
                let total = s.descendants.len() + t.descendants.len();
                let matched = t
                    .descendants
                    .clone()
                    .filter(|&k| pairs[k].is_some_and(|(p, _)| s.descendants.contains(&p)))
                    .count();
                if !moved && (s.kind != t.kind || total == 0 || 4 * matched < total) {
                    return None;
                }
                let ratio = 2 * matched * 1000 / total.max(1);
                Some((std::cmp::Reverse(ratio), s.distance(t), i, moved))
            })
            .min();
        if let Some((_, _, i, moved)) = candidate {
            taken[i] = true;
            let c = if moved {
                Refactoring
            } else if a[i].tokens == t.tokens {
                FormatOnly
            } else {
                class
            };
            pairs[j] = Some((i, c));
        }
    }
    // Children have priority over enclosing blocks spanning the same lines.
    for (j, pair) in pairs.into_iter().enumerate().rev() {
        let Some((i, c)) = pair else { continue };
        let (start, end) = a[i].source.lines;
        let (first, last) = b[j].source.lines;
        let last = if !b[j].descendants.is_empty() || !a[i].descendants.is_empty() {
            first
        } else {
            last
        };
        for n in first..=last {
            let slot = &mut links[(n - new.snapshot.lines.0) as usize];
            if slot.is_none() || (c == Refactoring && slot.is_some_and(|(_, v)| v == FormatOnly)) {
                *slot = Some(((start + (n - first)).min(end), c));
            }
        }
    }
}
pub(super) fn fill(
    old: &ParsedSymbol,
    new: &ParsedSymbol,
    links: &mut [Option<(u32, ChangeClass)>],
) {
    let lines = |s: &ParsedSymbol| (s.snapshot.lines.1 - s.snapshot.lines.0 + 1) as usize;
    if old.declaration.lines().count() != lines(old)
        || new.declaration.lines().count() != lines(new)
    {
        return;
    }
    if !old.degraded && !new.degraded {
        match_anchors(old, new, links);
    }
    let class = crate::classify::symbols(old, new).class;
    let before = super::super::lhdiff::Text::new(&old.declaration.lines().collect::<Vec<_>>());
    let after = super::super::lhdiff::Text::new(&new.declaration.lines().collect::<Vec<_>>());
    let mut used = vec![false; before.lines.len()];
    let start = old.snapshot.lines.0;
    for (p, _) in links.iter().flatten() {
        used[(*p - start) as usize] = true;
    }
    for j in 0..links.len() {
        if links[j].is_some() {
            continue;
        }
        if let Some((i, left, right)) = before.best(&after, j, &used) {
            let class = if class != Semantic {
                class
            } else if before.lines[i..i + left].concat() == after.lines[j..j + right].concat()
                && words(
                    old.snapshot.lang,
                    &old.declaration
                        .lines()
                        .skip(i)
                        .take(left)
                        .collect::<Vec<_>>()
                        .join(" "),
                ) == words(
                    new.snapshot.lang,
                    &new.declaration
                        .lines()
                        .skip(j)
                        .take(right)
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            {
                ChangeClass::FormatOnly
            } else {
                ChangeClass::Semantic
            };
            for link in &mut links[j..j + right] {
                link.get_or_insert((start + i as u32, class));
            }
            used[i..i + left].fill(true);
        }
    }
}
