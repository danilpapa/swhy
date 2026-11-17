//! Text normalisation used for hashes and similarity.
//!
//! Until E6 the «canonical form» of docs/TZ.md is the text without whitespace
//! and comments (E2, step 5: «до E6 — по тексту без пробелов и комментариев»).
//! It is computed by a small lexer over a byte range of the source, so it does
//! not depend on which parser found the range (tree-sitter or the SwiftSyntax
//! fallback, docs/decisions.md ADR-15). E6 replaces [`normalize`] with the
//! canonical form built from the syntax tree.

use std::ops::Range;

use crate::model::Lang;

/// Kind of a lexical token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// Identifier or keyword, including a backticked one (`` `default` ``).
    Ident,
    /// `@name` or `#name`: an attribute, a directive, an ObjC keyword.
    Word,
    /// String literal with quotes and prefixes (`"a"`, `@"a"`, `#"a"#`,
    /// `"""…"""`); Swift interpolation stays inside the token.
    Str,
    /// Character literal (ObjC).
    Char,
    Number,
    /// Operator or punctuation. Brackets, `,`, `;`, `:` are single
    /// characters; other operator characters form maximal runs.
    Punct,
}

/// One token: kind and byte range in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub range: Range<usize>,
}

impl Token {
    pub fn text<'a>(&self, src: &'a [u8]) -> &'a str {
        std::str::from_utf8(&src[self.range.clone()]).unwrap_or("")
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$' || b >= 0x80
}

fn is_ident_continue(b: u8) -> bool {
    is_ident_start(b) || b.is_ascii_digit()
}

fn is_operator(b: u8) -> bool {
    matches!(
        b,
        b'/' | b'='
            | b'-'
            | b'+'
            | b'!'
            | b'*'
            | b'%'
            | b'<'
            | b'>'
            | b'&'
            | b'|'
            | b'^'
            | b'~'
            | b'?'
            | b'.'
    )
}

/// Skips a Swift string body that starts after the opening quote(s). Handles
/// escapes and `\( … )` interpolation with nested strings. `hashes` is the
/// number of `#` of a raw string, `multiline` — `"""`.
fn skip_swift_string(src: &[u8], mut i: usize, hashes: usize, multiline: bool) -> usize {
    let close_len = if multiline { 3 } else { 1 };
    while i < src.len() {
        let b = src[i];
        if b == b'\\' {
            // An escape needs the same number of `#` after the backslash.
            let after = i + 1;
            let hashes_ok =
                src[after..].iter().take(hashes).all(|&h| h == b'#') && src.len() >= after + hashes;
            if hashes_ok {
                let j = after + hashes;
                if j < src.len() && src[j] == b'(' {
                    i = skip_interpolation(src, j + 1);
                    continue;
                }
                i = j + 1;
                continue;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            let quotes = src[i..]
                .iter()
                .take(close_len)
                .filter(|&&q| q == b'"')
                .count();
            let closing_hashes = src[i + close_len.min(src.len() - i)..]
                .iter()
                .take(hashes)
                .filter(|&&h| h == b'#')
                .count();
            if quotes == close_len && closing_hashes == hashes {
                return i + close_len + hashes;
            }
            i += 1;
            continue;
        }
        if b == b'\n' && !multiline {
            // An unterminated single-line string ends at the line end.
            return i;
        }
        i += 1;
    }
    src.len()
}

/// Skips `\( … )` content after the opening parenthesis.
fn skip_interpolation(src: &[u8], mut i: usize) -> usize {
    let mut depth = 1usize;
    while i < src.len() {
        match src[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b'"' => {
                let multiline = src[i..].starts_with(b"\"\"\"");
                i = skip_swift_string(src, i + if multiline { 3 } else { 1 }, 0, multiline);
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    src.len()
}

fn skip_c_string(src: &[u8], mut i: usize, quote: u8) -> usize {
    while i < src.len() {
        match src[i] {
            b'\\' => i += 2,
            b'\n' => return i,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    src.len()
}

/// Splits `src[range]` into tokens, dropping whitespace and comments.
pub fn tokens(lang: Lang, src: &[u8], range: Range<usize>) -> Vec<Token> {
    let end = range.end.min(src.len());
    let mut out = Vec::new();
    let mut i = range.start.min(end);
    while i < end {
        let b = src[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        // Comments.
        if src[i..end].starts_with(b"//") {
            while i < end && src[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if src[i..end].starts_with(b"/*") {
            i += 2;
            let mut depth = 1usize;
            while i < end && depth > 0 {
                if src[i..end].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else if lang == Lang::Swift && src[i..end].starts_with(b"/*") {
                    // Swift block comments nest; C ones do not.
                    depth += 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        let kind;
        match lang {
            Lang::Swift if b == b'"' || (b == b'#' && raw_string_start(&src[i..end])) => {
                let hashes = src[i..end].iter().take_while(|&&h| h == b'#').count();
                let q = i + hashes;
                let multiline = src[q..end].starts_with(b"\"\"\"");
                i = skip_swift_string(src, q + if multiline { 3 } else { 1 }, hashes, multiline);
                kind = TokenKind::Str;
            }
            Lang::ObjC if b == b'"' || (b == b'@' && src.get(i + 1) == Some(&b'"')) => {
                let q = if b == b'@' { i + 1 } else { i };
                i = skip_c_string(src, q + 1, b'"');
                kind = TokenKind::Str;
            }
            Lang::ObjC if b == b'\'' => {
                i = skip_c_string(src, i + 1, b'\'');
                kind = TokenKind::Char;
            }
            _ if b == b'`' => {
                i += 1;
                while i < end && src[i] != b'`' && src[i] != b'\n' {
                    i += 1;
                }
                i = (i + 1).min(end);
                kind = TokenKind::Ident;
            }
            _ if (b == b'@' || b == b'#') && src.get(i + 1).is_some_and(|&n| is_ident_start(n)) => {
                i += 1;
                while i < end && is_ident_continue(src[i]) {
                    i += 1;
                }
                kind = TokenKind::Word;
            }
            _ if is_ident_start(b) => {
                while i < end && is_ident_continue(src[i]) {
                    i += 1;
                }
                kind = TokenKind::Ident;
            }
            _ if b.is_ascii_digit() => {
                let hex = src[start..end].starts_with(b"0x") || src[start..end].starts_with(b"0X");
                while i < end {
                    let c = src[i];
                    let fraction = c == b'.' && src.get(i + 1).is_some_and(u8::is_ascii_digit);
                    let exponent_sign = (c == b'-' || c == b'+')
                        && if hex {
                            matches!(src[i - 1], b'p' | b'P')
                        } else {
                            matches!(src[i - 1], b'e' | b'E')
                        };
                    if c.is_ascii_alphanumeric() || c == b'_' || fraction || exponent_sign {
                        i += 1;
                    } else {
                        break;
                    }
                }
                kind = TokenKind::Number;
            }
            _ if is_operator(b) => {
                while i < end && is_operator(src[i]) {
                    // A comment start ends an operator run.
                    if src[i..end].starts_with(b"//") || src[i..end].starts_with(b"/*") {
                        break;
                    }
                    i += 1;
                }
                if i == start {
                    i += 1;
                }
                kind = TokenKind::Punct;
            }
            _ => {
                // Single UTF-8 character of punctuation.
                i += utf8_len(b);
                kind = TokenKind::Punct;
            }
        }
        let stop = i.min(end);
        out.push(Token {
            kind,
            range: start..stop,
        });
        i = stop;
    }
    out
}

fn raw_string_start(s: &[u8]) -> bool {
    let hashes = s.iter().take_while(|&&h| h == b'#').count();
    hashes > 0 && s.get(hashes) == Some(&b'"')
}

fn utf8_len(b: u8) -> usize {
    match b {
        0xF0..=0xFF => 4,
        0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        _ => 1,
    }
}

/// Normalised text of the ranges: their tokens joined by one space. Whitespace
/// and comments do not change it; whitespace inside string literals does.
pub fn normalize(lang: Lang, src: &[u8], ranges: &[Range<usize>]) -> String {
    let mut out = String::new();
    for range in ranges {
        for token in tokens(lang, src, range.clone()) {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(token.text(src));
        }
    }
    out
}

/// blake3 of a normalised text.
pub fn hash(normalized: &str) -> [u8; 32] {
    *blake3::hash(normalized.as_bytes()).as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lang: Lang, s: &str) -> Vec<String> {
        tokens(lang, s.as_bytes(), 0..s.len())
            .iter()
            .map(|t| t.text(s.as_bytes()).to_string())
            .collect()
    }

    fn norm(lang: Lang, s: &str) -> String {
        normalize(lang, s.as_bytes(), &[0..s.len()])
    }

    #[test]
    fn whitespace_and_comments_do_not_change_the_normal_form() {
        let a = "func f(a: Int) -> Int {\n    return a+1 // add\n}";
        let b = "func f( a : Int )->Int{ /* sum */ return a + 1 }";
        assert_eq!(norm(Lang::Swift, a), norm(Lang::Swift, b));
        assert_eq!(
            norm(Lang::Swift, a),
            "func f ( a : Int ) -> Int { return a + 1 }"
        );
    }

    #[test]
    fn whitespace_inside_strings_matters() {
        assert_ne!(
            norm(Lang::Swift, r#"let s = "a b""#),
            norm(Lang::Swift, r#"let s = "a  b""#)
        );
        assert_eq!(
            texts(Lang::Swift, r#"x = "a \(f("b // c")) d" // e"#),
            vec!["x", "=", r#""a \(f("b // c")) d""#]
        );
    }

    #[test]
    fn swift_string_forms() {
        assert_eq!(
            texts(
                Lang::Swift,
                "a = \"\"\"\nline \"q\"\n\"\"\" + #\"raw \"x\" \\n\"# + b"
            ),
            vec![
                "a",
                "=",
                "\"\"\"\nline \"q\"\n\"\"\"",
                "+",
                "#\"raw \"x\" \\n\"#",
                "+",
                "b"
            ]
        );
    }

    #[test]
    fn swift_block_comments_nest_objc_ones_do_not() {
        assert_eq!(texts(Lang::Swift, "a /* x /* y */ z */ b"), vec!["a", "b"]);
        assert_eq!(
            texts(Lang::ObjC, "a /* x /* y */ z */ b"),
            vec!["a", "z", "*/", "b"]
        );
    }

    #[test]
    fn objc_literals_and_words() {
        assert_eq!(
            texts(
                Lang::ObjC,
                r#"@property NSString *s = @"pack Id"; c = 'x';"#
            ),
            vec![
                "@property",
                "NSString",
                "*",
                "s",
                "=",
                r#"@"pack Id""#,
                ";",
                "c",
                "=",
                "'x'",
                ";"
            ]
        );
    }

    #[test]
    fn numbers_ranges_and_attributes() {
        assert_eq!(
            texts(
                Lang::Swift,
                "@MainActor for i in 0..<10 { x = 1.5e-3 + 0x1F }"
            ),
            vec![
                "@MainActor",
                "for",
                "i",
                "in",
                "0",
                "..<",
                "10",
                "{",
                "x",
                "=",
                "1.5e-3",
                "+",
                "0x1F",
                "}"
            ]
        );
        assert_eq!(texts(Lang::Swift, "#if DEBUG"), vec!["#if", "DEBUG"]);
        assert_eq!(texts(Lang::Swift, "`default`"), vec!["`default`"]);
    }

    #[test]
    fn ranges_are_respected_and_hash_is_blake3() {
        let s = "aaa bbb ccc";
        assert_eq!(
            normalize(Lang::Swift, s.as_bytes(), &[4..7, 0..3]),
            "bbb aaa"
        );
        assert_eq!(hash("x"), *blake3::hash(b"x").as_bytes());
    }

    #[test]
    fn unterminated_input_does_not_panic() {
        for s in [
            "\"abc",
            "/* x",
            "\"\"\"\nabc",
            "#\"abc",
            "\"a \\(b",
            "'",
            "@\"",
            "0x",
            "`a",
        ] {
            let _ = texts(Lang::Swift, s);
            let _ = texts(Lang::ObjC, s);
        }
    }
}
