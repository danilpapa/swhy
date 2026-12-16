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
    fn header<'a>(s: &Statement<'a>) -> Vec<&'a str> {
        s.tokens
            .iter()
            .map(|t| t.1)
            .take_while(|t| *t != "{")
            .collect()
    }
    fn forward(x: &[&str], y: &[&str]) -> bool {
        match (x, y) {
            (["if", "let", condition @ ..], ["guard", "let", check @ .., "else"]) => {
                condition == check
            }
            (["for", _, "in", seq @ ..], _) => {
                let Some(pos) = y.iter().position(|&s| matches!(s, "forEach" | "map")) else {
                    return false;
                };
                pos > 0 && y[pos - 1] == "." && &y[..pos - 1] == seq
            }
            (["if", condition @ ..], ["switch", value @ ..]) => condition
                .strip_prefix(value)
                .is_some_and(|tail| tail.first() == Some(&"==")),
            _ => {
                let Some(wait) = y.iter().position(|&s| s == "await") else {
                    return false;
                };
                let call = &y[wait + 1..];
                let call = call
                    .strip_suffix(&[")"])
                    .and_then(|v| v.strip_suffix(&["("]))
                    .unwrap_or(call);
                !x.is_empty() && x == call
            }
        }
    }
    let (x, y) = (header(a), header(b));
    (!a.descendants.is_empty() && forward(&x, &y)) || (!b.descendants.is_empty() && forward(&y, &x))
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
                let c = if !exact
                    || (class == Semantic
                        && t.source.lines.0 == new.snapshot.lines.0
                        && new.snapshot.lines.0 == new.snapshot.lines.1)
                {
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
    // A physical line can hold several statements. A changed guard
    // condition must not be hidden by an unchanged inline return.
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
            if slot.is_none_or(|(_, v)| c > v) {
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

#[cfg(test)]
mod tests {
    use super::*;
    fn classify(a: &str, b: &str) -> Vec<Option<(u32, ChangeClass)>> {
        let parse = |body: &str| {
            crate::parse::parse_source(
                "A.swift",
                format!("func f() async {{\n{body}\n}}").as_bytes(),
            )
            .symbols
            .remove(0)
        };
        let (old, new) = (parse(a), parse(b));
        let mut map = vec![None; new.declaration.lines().count()];
        fill(&old, &new, &mut map);
        map
    }
    #[test]
    fn migrations_work_in_both_directions() {
        for (x, y) in [
            (
                "if let x = value {\n print(x)\n}",
                "guard let x = value else { return }\nprint(x)",
            ),
            (
                "for x in values {\n print(x)\n}",
                "values.forEach { x in\n print(x)\n}",
            ),
            (
                "for x in values {\n print(x)\n}",
                "values.map { x in\n print(x)\n}",
            ),
            (
                "if x == 1 {\n print(x)\n} else {\n print(0)\n}",
                "switch x {\ncase 1:\n print(x)\ndefault:\n print(0)\n}",
            ),
            (
                "load { value in\n print(value)\n}",
                "let value = await load()\nprint(value)",
            ),
        ] {
            for (a, b) in [(x, y), (y, x)] {
                let map = classify(a, b);
                assert_eq!(map[1], Some((2, Refactoring)), "{a} -> {b}: {map:?}");
                let print = |s: &str| s.lines().position(|l| l.contains("print")).unwrap() + 1;
                assert_eq!(map[print(b)].unwrap().0, print(a) as u32 + 1);
            }
        }
    }
    #[test]
    fn substring_is_not_a_migration() {
        for (a, b) in [
            (
                "load { value in\n print(value)\n}",
                "let value = await reload()\nprint(value)",
            ),
            (
                "if index == 1 {\n print(1)\n}",
                "switch x {\ncase 1:\n print(1)\ndefault: break\n}",
            ),
            (
                "for x in values {\n print(x)\n}",
                "other.values.map { x in\n print(x)\n}",
            ),
        ] {
            assert!(classify(a, b)[1].is_none_or(|(_, c)| c == Semantic));
        }
    }
    #[test]
    fn rename_differs_from_literal_edit() {
        let a = "let x = 1\nprint(x)";
        assert_eq!(classify(a, "let y = 1\nprint(y)")[2], Some((3, RenameOnly)));
        assert_eq!(classify(a, "let y = 2\nprint(y)")[1], Some((2, Semantic)));
    }

    #[test]
    fn degraded_symbols_use_text_instead_of_stale_anchors() {
        let parse = |s: &str| {
            crate::parse::parse_source("A.swift", s.as_bytes())
                .symbols
                .remove(0)
        };
        let mut a = parse("func f() {\n run(1)\n}");
        let mut b = parse("func f() {\n run(2)\n}");
        a.degraded = true;
        b.anchors.clone_from(&a.anchors);
        let mut links = vec![None; 3];
        fill(&a, &b, &mut links);
        assert_eq!(links[1], Some((2, Semantic)));
    }

    #[test]
    fn edits_on_a_shared_line_are_semantic() {
        let parse = |s: &str| {
            crate::parse::parse_source("A.swift", s.as_bytes())
                .symbols
                .remove(0)
        };
        let a = parse("func f() { let x = 1; print(0); print(x) }");
        let b = parse("func f() { let y = 2; print(0); print(y) }");
        let mut links = vec![None];
        fill(&a, &b, &mut links);
        assert_eq!(links[0], Some((1, Semantic)));
    }

    #[test]
    fn inline_return_does_not_hide_a_new_condition() {
        assert_eq!(
            classify(
                "guard ok else { return }",
                "guard ok, ready else { return }"
            )[1],
            Some((2, Semantic))
        );
    }
}
