//! Objective-C pre-pass that keeps byte offsets (docs/TZ.md, «tree-sitter-objc:
//! предобработка обязательна»).
//!
//! Without it `NS_ASSUME_NONNULL_BEGIN/END`, `NS_DESIGNATED_INITIALIZER`,
//! `NS_ENUM`, `NS_OPTIONS` break the parse of a whole `@interface`. The
//! listed macros and `__attribute__((…))` are replaced with spaces of the same
//! length; `typedef NS_ENUM(T, Name)` and `typedef NS_OPTIONS(T, Name)` are
//! rewritten to `enum Name : T` padded with spaces. Line breaks are kept, so
//! byte offsets and line numbers do not change.

/// Macros replaced with spaces (the list of docs/TZ.md).
pub const BLANKED_MACROS: &[&str] = &[
    "NS_ASSUME_NONNULL_BEGIN",
    "NS_ASSUME_NONNULL_END",
    "NS_DESIGNATED_INITIALIZER",
    "NS_REQUIRES_SUPER",
    "NS_UNAVAILABLE",
];

/// Enum macros rewritten to `enum Name : T`: `NS_ENUM` and `NS_OPTIONS` of
/// docs/TZ.md and `NS_CLOSED_ENUM`, which has the same arguments
/// (docs/decisions.md ADR-17).
pub const ENUM_MACROS: &[&str] = &["NS_ENUM", "NS_OPTIONS", "NS_CLOSED_ENUM"];

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The identifier at `i` is a whole word.
fn word_at(src: &[u8], i: usize, word: &str) -> bool {
    src[i..].starts_with(word.as_bytes())
        && (i == 0 || !is_ident(src[i - 1]))
        && src.get(i + word.len()).is_none_or(|&b| !is_ident(b))
}

/// Replaces `out[range]` with spaces, keeping line breaks.
fn blank(out: &mut [u8], range: std::ops::Range<usize>) {
    for b in &mut out[range] {
        if *b != b'\n' && *b != b'\r' {
            *b = b' ';
        }
    }
}

/// End of the balanced parentheses that open at `open` (exclusive), or
/// `None` when they are not closed.
fn balanced(src: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in src.iter().enumerate().skip(open) {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn skip_space(src: &[u8], mut i: usize) -> usize {
    while i < src.len() && src[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Rewrites `typedef NS_ENUM(T, Name)` starting at `start` (the `t` of
/// `typedef`) in place. Returns the end of the rewritten text.
fn rewrite_enum(src: &[u8], out: &mut [u8], start: usize) -> Option<usize> {
    let after_typedef = skip_space(src, start + "typedef".len());
    let macro_name = ENUM_MACROS
        .iter()
        .find(|m| word_at(src, after_typedef, m))?;
    let open = skip_space(src, after_typedef + macro_name.len());
    if src.get(open) != Some(&b'(') {
        return None;
    }
    let close = balanced(src, open)?;
    let inner = std::str::from_utf8(&src[open + 1..close - 1]).ok()?;
    let (ty, name) = inner.rsplit_once(',')?;
    let (ty, name) = (ty.trim(), name.trim());
    if name.is_empty() || ty.is_empty() || !name.bytes().all(is_ident) {
        return None;
    }
    // Whitespace inside the type collapses to one space.
    let replacement = format!("enum {name} : {ty}")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    // Line breaks stay where they are: the replacement goes into the first
    // line of the macro and is used only when it fits there.
    let first_line_end = src[start..close]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(close, |p| start + p);
    if replacement.len() > first_line_end - start {
        return None;
    }
    blank(out, start..close);
    out[start..start + replacement.len()].copy_from_slice(replacement.as_bytes());
    Some(close)
}

/// Pre-processed copy of `src` of the same length with the same line breaks.
pub fn prepass(src: &[u8]) -> Vec<u8> {
    let mut out = src.to_vec();
    let mut i = 0;
    while i < src.len() {
        let b = src[i];
        // Skip comments, strings and character literals: macros there are text.
        if src[i..].starts_with(b"//") {
            while i < src.len() && src[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if src[i..].starts_with(b"/*") {
            i += 2;
            while i < src.len() && !src[i..].starts_with(b"*/") {
                i += 1;
            }
            i = (i + 2).min(src.len());
            continue;
        }
        if b == b'"' || b == b'\'' {
            i += 1;
            while i < src.len() && src[i] != b && src[i] != b'\n' {
                if src[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(src.len());
            continue;
        }
        if !is_ident(b) || (i > 0 && is_ident(src[i - 1])) {
            i += 1;
            continue;
        }
        if let Some(m) = BLANKED_MACROS.iter().find(|m| word_at(src, i, m)) {
            blank(&mut out, i..i + m.len());
            i += m.len();
            continue;
        }
        if word_at(src, i, "__attribute__") {
            let open = skip_space(src, i + "__attribute__".len());
            if src.get(open) == Some(&b'(')
                && let Some(close) = balanced(src, open)
            {
                blank(&mut out, i..close);
                i = close;
                continue;
            }
        }
        if word_at(src, i, "typedef")
            && let Some(end) = rewrite_enum(src, &mut out, i)
        {
            i = end;
            continue;
        }
        while i < src.len() && is_ident(src[i]) {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &str) -> String {
        let out = prepass(s.as_bytes());
        assert_eq!(out.len(), s.len());
        let out = String::from_utf8(out).unwrap();
        let breaks = |t: &str| {
            t.bytes()
                .enumerate()
                .filter(|(_, b)| *b == b'\n')
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        assert_eq!(breaks(&out), breaks(s), "line breaks moved");
        out
    }

    #[test]
    fn listed_macros_become_spaces() {
        let s = "NS_ASSUME_NONNULL_BEGIN\n- (instancetype)init NS_DESIGNATED_INITIALIZER;\n- (void)a NS_REQUIRES_SUPER;\n- (instancetype)new NS_UNAVAILABLE;\nNS_ASSUME_NONNULL_END\n";
        let out = run(s);
        assert!(!out.contains("NS_"));
        assert!(out.contains("- (instancetype)init                          ;"));
    }

    #[test]
    fn attribute_with_nested_parentheses_across_lines() {
        let out = run("- (void)a __attribute__((deprecated(\"x\"),\n  unavailable));\nint b;");
        assert_eq!(
            out,
            "- (void)a                                \n               ;\nint b;"
        );
    }

    #[test]
    fn ns_enum_and_ns_options_become_enums() {
        assert_eq!(
            run("typedef NS_ENUM(NSInteger, CardKind) {\n    CardKindA,\n};"),
            "enum CardKind : NSInteger            {\n    CardKindA,\n};"
        );
        assert_eq!(
            run("typedef NS_CLOSED_ENUM(uint64_t, State) {"),
            "enum State : uint64_t                   {"
        );
        assert_eq!(
            run("typedef NS_OPTIONS(NSUInteger, Flags) { FlagA = 1 << 0 };"),
            "enum Flags : NSUInteger               { FlagA = 1 << 0 };"
        );
    }

    #[test]
    fn macros_in_comments_strings_and_longer_words_stay() {
        let s = "// NS_UNAVAILABLE\nNSString *s = @\"NS_UNAVAILABLE\"; int MY_NS_UNAVAILABLE_X;";
        assert_eq!(run(s), s);
    }

    #[test]
    fn malformed_input_is_left_alone() {
        for s in [
            "__attribute__((x",
            "typedef NS_ENUM(",
            "typedef NS_ENUM(NSInteger)",
            "\"abc",
        ] {
            assert_eq!(run(s), s);
        }
    }
}
