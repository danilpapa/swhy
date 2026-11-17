//! Symbol keys and snapshots: from [`RawSymbol`]s of a front-end to
//! [`ParsedSymbol`]s.
//!
//! Key format (docs/TZ.md, «Формат ключа символа»):
//! `<lang>:<container>.<name>(<labels>)`, the container is the chain of
//! enclosing types, a global symbol has the container `<global>`, a top-level
//! type has no container (`swift:CardViewModel`, docs/decisions.md ADR-16).

use std::collections::HashMap;

use super::{LineIndex, ParsedFile, ParsedSymbol, RawSymbol, StatementAnchor, canon, skeleton};
use crate::model::{Anchor, Lang, SymbolKey, SymbolKind, SymbolSnapshot};

/// Container of global functions and properties.
pub const GLOBAL: &str = "<global>";

/// Key without the `#n` suffix.
pub fn base_key(lang: Lang, container: &[String], name: &str, kind: SymbolKind) -> String {
    let prefix = lang.prefix();
    if container.is_empty() {
        if kind == SymbolKind::Type {
            format!("{prefix}:{name}")
        } else {
            format!("{prefix}:{GLOBAL}.{name}")
        }
    } else {
        format!("{prefix}:{}.{name}", container.join("."))
    }
}

/// Text shown for a statement: the whole statement, or only its first line
/// when it has nested blocks.
fn raw_text(src: &[u8], range: &std::ops::Range<usize>, compound: bool) -> String {
    let text = String::from_utf8_lossy(&src[range.clone()]);
    if compound {
        text.lines().next().unwrap_or("").trim_end().to_string()
    } else {
        text.into_owned()
    }
}

/// Builds the symbols of one file. Keys have no `#n` suffix yet.
pub fn build(lang: Lang, path: &str, src: &[u8], raw: Vec<RawSymbol>) -> Vec<ParsedSymbol> {
    let lines = LineIndex::new(src);
    raw.into_iter()
        .map(|r| {
            let key = base_key(lang, &r.container, &r.name, r.kind);
            let signature_text = canon::normalize(lang, src, &r.signature);
            let body_text = match &r.body {
                Some(body) => canon::normalize(lang, src, std::slice::from_ref(body)),
                None => String::new(),
            };
            let skeleton = skeleton::build(lang, src, r.body.clone(), &r.params);
            let anchors = r
                .statements
                .iter()
                .map(|s| StatementAnchor {
                    anchor: Anchor {
                        symbol: SymbolKey(key.clone()),
                        tree_path: s.path.clone(),
                        canon_hash: canon::hash(&canon::normalize(
                            lang,
                            src,
                            std::slice::from_ref(&s.range),
                        )),
                        raw_text: raw_text(src, &s.range, s.compound),
                    },
                    lines: lines.lines(&s.range),
                })
                .collect();
            ParsedSymbol {
                snapshot: SymbolSnapshot {
                    key: SymbolKey(key.clone()),
                    kind: r.kind,
                    lang,
                    path: path.to_string(),
                    lines: lines.lines(&r.range),
                    body_hash: canon::hash(&body_text),
                    signature_hash: canon::hash(&signature_text),
                    skeleton,
                },
                base_key: key,
                decl_only: r.decl_only,
                in_extension: r.in_extension,
                conditional: r.conditional,
                degraded: r.degraded,
                bytes: (
                    u32::try_from(r.range.start).unwrap_or(u32::MAX),
                    u32::try_from(r.range.end).unwrap_or(u32::MAX),
                ),
                signature_text,
                body_text,
                anchors,
            }
        })
        .collect()
}

/// Numbers namesakes of one revision: the second symbol with the same key
/// gets `#2`, the third `#3`, in the order «file path, then position»
/// (docs/TZ.md: «Суффикс считается в каждой ревизии заново»). Declarations
/// without a body and definitions are numbered separately, so that an ObjC
/// method declared in `.h` and defined in `.m` keeps one key
/// (docs/decisions.md ADR-16). Calling it again on the same files gives the
/// same keys.
pub fn disambiguate(files: &mut [ParsedFile]) {
    let mut order: Vec<(String, u32, usize, usize)> = Vec::new();
    for (fi, file) in files.iter().enumerate() {
        for (si, symbol) in file.symbols.iter().enumerate() {
            order.push((file.path.clone(), symbol.bytes.0, fi, si));
        }
    }
    order.sort();
    let mut seen: HashMap<(String, bool), u32> = HashMap::new();
    for (_, _, fi, si) in order {
        let symbol = &mut files[fi].symbols[si];
        let n = seen
            .entry((symbol.base_key.clone(), symbol.decl_only))
            .or_insert(0);
        *n += 1;
        let key = if *n == 1 {
            symbol.base_key.clone()
        } else {
            format!("{}#{n}", symbol.base_key)
        };
        symbol.snapshot.key = SymbolKey(key.clone());
        for anchor in &mut symbol.anchors {
            anchor.anchor.symbol = SymbolKey(key.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_shapes() {
        let c = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            base_key(Lang::Swift, &c(&["A", "B"]), "f()", SymbolKind::Method),
            "swift:A.B.f()"
        );
        assert_eq!(
            base_key(Lang::Swift, &[], "f(_:)", SymbolKind::Function),
            "swift:<global>.f(_:)"
        );
        assert_eq!(
            base_key(Lang::Swift, &[], "Card", SymbolKind::Type),
            "swift:Card"
        );
        assert_eq!(
            base_key(Lang::ObjC, &c(&["C"]), "+shared", SymbolKind::ObjCMethod),
            "objc:C.+shared"
        );
    }
}
