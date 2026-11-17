//! Type-free skeleton of a method for cross-language matching
//! (docs/TZ.md, E9, step 4). E2 collects the raw elements from the tokens of
//! the body; E9 adds the name normalisation of step 2 and the scoring.
//!
//! The skeleton is lexical (docs/decisions.md ADR-15): it is computed from
//! [`canon::tokens`] of the body, so Swift files parsed by tree-sitter and by
//! the SwiftSyntax fallback get the same skeleton.

use std::ops::Range;

use super::{
    RawParam,
    canon::{self, Token, TokenKind},
};
use crate::model::{ControlShape, Lang, Skeleton};

/// Keywords followed by `(` that are not calls.
const NOT_CALLS: &[&str] = &[
    "if",
    "guard",
    "while",
    "for",
    "switch",
    "case",
    "return",
    "catch",
    "throw",
    "try",
    "await",
    "in",
    "is",
    "as",
    "where",
    "else",
    "repeat",
    "do",
    "let",
    "var",
    "sizeof",
    "typeof",
    "__typeof",
    "__typeof__",
    "defer",
    "some",
    "any",
    "func",
    "init",
    "get",
    "set",
    "willSet",
    "didSet",
    "inout",
];

/// Keywords that are not identifiers for the bag of words.
const KEYWORDS: &[&str] = &[
    // Swift
    "if",
    "else",
    "guard",
    "switch",
    "case",
    "default",
    "for",
    "in",
    "while",
    "repeat",
    "do",
    "catch",
    "try",
    "throw",
    "throws",
    "rethrows",
    "return",
    "break",
    "continue",
    "fallthrough",
    "let",
    "var",
    "func",
    "init",
    "deinit",
    "subscript",
    "class",
    "struct",
    "enum",
    "protocol",
    "extension",
    "actor",
    "static",
    "final",
    "private",
    "fileprivate",
    "internal",
    "public",
    "open",
    "package",
    "override",
    "mutating",
    "nonmutating",
    "lazy",
    "weak",
    "unowned",
    "inout",
    "is",
    "as",
    "where",
    "defer",
    "async",
    "await",
    "some",
    "any",
    "typealias",
    "associatedtype",
    "import",
    "get",
    "set",
    "willSet",
    "didSet",
    "super",
    "Self",
    "_",
    // C and ObjC
    "void",
    "int",
    "long",
    "short",
    "char",
    "float",
    "double",
    "unsigned",
    "signed",
    "const",
    "volatile",
    "struct",
    "union",
    "typedef",
    "extern",
    "sizeof",
    "goto",
    "id",
    "instancetype",
    "auto",
    "register",
    "inline",
    "__weak",
    "__strong",
    "__block",
    "__unsafe_unretained",
    "nonnull",
    "nullable",
    "_Nonnull",
    "_Nullable",
    "__kindof",
];

/// Words dropped from the bag (docs/TZ.md: «без `self`, `NS`, `nil`»).
const DROPPED_WORDS: &[&str] = &["self", "ns", "nil"];

/// Names of completion parameters (docs/TZ.md, E9, step 2).
const COMPLETION_NAMES: &[&str] = &[
    "completion",
    "completionhandler",
    "completionblock",
    "withcompletion",
    "withcompletionhandler",
    "withblock",
    "handler",
    "callback",
    "block",
    "reply",
];

/// Bridged ObjC types (docs/TZ.md: «`NSString` → `String`, `NSArray` →
/// `Array`, `NSDictionary` → `Dictionary`»).
const BRIDGES: &[(&str, &str)] = &[
    ("NSString", "String"),
    ("NSMutableString", "String"),
    ("NSArray", "Array"),
    ("NSMutableArray", "Array"),
    ("NSDictionary", "Dictionary"),
    ("NSMutableDictionary", "Dictionary"),
    ("NSSet", "Set"),
    ("NSMutableSet", "Set"),
    ("NSData", "Data"),
    ("NSMutableData", "Data"),
    ("NSDate", "Date"),
    ("NSURL", "URL"),
    ("NSError", "Error"),
    ("NSInteger", "Int"),
    ("NSUInteger", "UInt"),
    ("BOOL", "Bool"),
];

/// Upper-case identifiers that are values, not types.
const NOT_TYPES: &[&str] = &["YES", "NO", "NULL", "TRUE", "FALSE", "Nil"];

/// Splits an identifier by camelCase and `_` into lower-case words:
/// `URLForKey` → `url`, `for`, `key`.
pub fn split_words(ident: &str) -> Vec<String> {
    let ident = ident.trim_matches('`');
    let chars: Vec<char> = ident.chars().collect();
    let mut words = Vec::new();
    let mut current = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' || c == '$' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        let boundary = c.is_uppercase()
            && prev.is_some_and(|p| {
                p.is_lowercase()
                    || p.is_ascii_digit()
                    || (p.is_uppercase() && next.is_some_and(char::is_lowercase))
            });
        let digit_boundary = c.is_ascii_digit() != prev.is_some_and(|p| p.is_ascii_digit())
            && prev.is_some_and(|p| p != '_');
        if (boundary || digit_boundary) && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        current.extend(c.to_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Type name without the `NS` prefix and with bridges.
fn bridge_type(name: &str) -> String {
    if let Some((_, to)) = BRIDGES.iter().find(|(from, _)| *from == name) {
        return (*to).to_string();
    }
    match name.strip_prefix("NS") {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_uppercase()) => rest.to_string(),
        _ => name.to_string(),
    }
}

fn is_completion(param: &RawParam) -> bool {
    let label = param.label.to_ascii_lowercase();
    let name = param.name.to_ascii_lowercase();
    COMPLETION_NAMES.contains(&label.as_str())
        || COMPLETION_NAMES.contains(&name.as_str())
        || label.ends_with("completion")
        || label.ends_with("completionhandler")
}

fn is_error_out(param: &RawParam) -> bool {
    let t: String = param.type_text.split_whitespace().collect();
    t.contains("NSError**")
        || t.contains("NSError*_Nullable*")
        || t.contains("NSError*__autoreleasing*")
}

/// Index of the token that closes the bracket at `open`, or the end.
fn matching(tokens: &[Token], src: &[u8], open: usize) -> usize {
    let (o, c) = match tokens[open].text(src) {
        "(" => ("(", ")"),
        "[" => ("[", "]"),
        _ => ("{", "}"),
    };
    let mut depth = 0usize;
    for (j, t) in tokens.iter().enumerate().skip(open) {
        let text = t.text(src);
        if text == o {
            depth += 1;
        } else if text == c {
            depth -= 1;
            if depth == 0 {
                return j;
            }
        }
    }
    tokens.len()
}

/// Labels of the arguments between `open` and its closing parenthesis:
/// `(a, bar: b)` → `_:bar:`.
fn call_labels(tokens: &[Token], src: &[u8], open: usize, close: usize) -> String {
    if close == open + 1 {
        return String::new();
    }
    let mut labels = String::new();
    let mut depth = 0usize;
    let mut arg_start = open + 1;
    let mut j = open + 1;
    let push = |labels: &mut String, start: usize| {
        let label = match (tokens.get(start), tokens.get(start + 1)) {
            (Some(a), Some(b))
                if a.kind == TokenKind::Ident && b.text(src) == ":" && start + 1 < close =>
            {
                a.text(src).trim_matches('`').to_string()
            }
            _ => "_".to_string(),
        };
        labels.push_str(&label);
        labels.push(':');
    };
    while j < close {
        match tokens[j].text(src) {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                push(&mut labels, arg_start);
                arg_start = j + 1;
            }
            _ => {}
        }
        j += 1;
    }
    push(&mut labels, arg_start);
    labels
}

/// Selector of the ObjC message between `open` (`[`) and `close` (`]`):
/// `[x foo:a bar:b]` → `foo:bar:`, `[self reload]` → `reload`.
fn message_selector(tokens: &[Token], src: &[u8], open: usize, close: usize) -> Option<String> {
    let mut depth = 0usize;
    let mut pieces = String::new();
    let mut top_level = Vec::new();
    for j in open + 1..close {
        let text = tokens[j].text(src);
        match text {
            "(" | "[" | "{" => {
                if depth == 0 {
                    top_level.push(j);
                }
                depth += 1;
                continue;
            }
            ")" | "]" | "}" => {
                depth = depth.saturating_sub(1);
                continue;
            }
            _ => {}
        }
        if depth != 0 {
            continue;
        }
        top_level.push(j);
        // `piece:`; the receiver is never followed by `:`.
        if tokens[j].kind == TokenKind::Ident
            && tokens.get(j + 1).is_some_and(|t| t.text(src) == ":")
            && !top_level.is_empty()
            && top_level.len() > 1
        {
            pieces.push_str(tokens[j].text(src));
            pieces.push(':');
        }
    }
    if !pieces.is_empty() {
        return Some(pieces);
    }
    // Unary message: receiver then one identifier.
    let last = *top_level.last()?;
    (top_level.len() >= 2 && tokens[last].kind == TokenKind::Ident && last + 1 == close)
        .then(|| tokens[last].text(src).to_string())
}

/// Skeleton of a body. A symbol without a body has an empty skeleton with
/// only the parameter count.
pub fn build(lang: Lang, src: &[u8], body: Option<Range<usize>>, params: &[RawParam]) -> Skeleton {
    let mut sk = Skeleton {
        param_count: u32::try_from(
            params
                .iter()
                .filter(|p| !is_completion(p) && !is_error_out(p))
                .count(),
        )
        .unwrap_or(u32::MAX),
        ..Skeleton::default()
    };
    let Some(body) = body else {
        return sk;
    };
    let tokens = canon::tokens(lang, src, body);
    let mut control = ControlShape::default();
    for (i, t) in tokens.iter().enumerate() {
        let text = t.text(src);
        match t.kind {
            TokenKind::Ident => {
                let next = tokens.get(i + 1).map(|n| n.text(src));
                let prev = i.checked_sub(1).map(|p| tokens[p].text(src));
                match text {
                    "if" => control.ifs += 1,
                    "for" => control.fors += 1,
                    "switch" => control.switches += 1,
                    "return" => control.returns += 1,
                    _ => {}
                }
                // Calls: `name(…)`, not a declaration (`func name(`).
                if next == Some("(")
                    && !NOT_CALLS.contains(&text)
                    && !matches!(prev, Some("func") | Some("@selector"))
                {
                    let close = matching(&tokens, src, i + 1);
                    let labels = call_labels(&tokens, src, i + 1, close.min(tokens.len()));
                    sk.selectors
                        .insert(format!("{}({labels})", text.trim_matches('`')));
                }
                // Words.
                let word_source = match text {
                    "YES" => "true",
                    "NO" => "false",
                    other => other,
                };
                if !KEYWORDS.contains(&word_source) {
                    for word in split_words(word_source) {
                        if !DROPPED_WORDS.contains(&word.as_str()) {
                            *sk.words.entry(word).or_insert(0) += 1;
                        }
                    }
                }
                // Types: capitalised identifiers; in ObjC not a C call.
                let first_upper = text.chars().next().is_some_and(|c| c.is_uppercase());
                let c_call = lang == Lang::ObjC && next == Some("(");
                if first_upper && !NOT_TYPES.contains(&text) && !c_call {
                    sk.types.insert(bridge_type(text));
                }
            }
            TokenKind::Str => {
                let s = text.strip_prefix('@').unwrap_or(text);
                let s = s.trim_matches('#');
                let s = s
                    .strip_prefix("\"\"\"")
                    .and_then(|s| s.strip_suffix("\"\"\""))
                    .or_else(|| s.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
                    .unwrap_or(s);
                sk.string_literals.insert(s.to_string());
            }
            TokenKind::Number => {
                sk.numbers.insert(text.to_string());
            }
            TokenKind::Punct if lang == Lang::ObjC && text == "[" => {
                let close = matching(&tokens, src, i);
                if close < tokens.len()
                    && let Some(selector) = message_selector(&tokens, src, i, close)
                {
                    sk.selectors.insert(selector);
                }
            }
            _ => {}
        }
    }
    sk.control = control;
    sk
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(label: &str, name: &str, ty: &str) -> RawParam {
        RawParam {
            label: label.into(),
            name: name.into(),
            type_text: ty.into(),
        }
    }

    fn sk(lang: Lang, body: &str, params: &[RawParam]) -> Skeleton {
        build(lang, body.as_bytes(), Some(0..body.len()), params)
    }

    #[test]
    fn camel_case_words() {
        assert_eq!(split_words("URLForKey"), vec!["url", "for", "key"]);
        assert_eq!(
            split_words("loadCardsWithId"),
            vec!["load", "cards", "with", "id"]
        );
        assert_eq!(split_words("NSString"), vec!["ns", "string"]);
        assert_eq!(
            split_words("snake_case_name"),
            vec!["snake", "case", "name"]
        );
        assert_eq!(split_words("utf8String"), vec!["utf", "8", "string"]);
    }

    #[test]
    fn swift_skeleton() {
        let s = sk(
            Lang::Swift,
            r#"{ if let x = cache[id] { return x }
                 self.api.fetch(id, bar: "packId", count: 42) { r in completion(r) }
                 for i in items { switch i { default: return } } }"#,
            &[
                param("id", "id", "String"),
                param("completion", "completion", "(Int) -> Void"),
            ],
        );
        assert!(
            s.selectors.contains("fetch(_:bar:count:)"),
            "{:?}",
            s.selectors
        );
        assert!(s.selectors.contains("completion(_:)"));
        assert_eq!(s.string_literals.iter().collect::<Vec<_>>(), vec!["packId"]);
        assert!(s.numbers.contains("42"));
        assert_eq!(s.param_count, 1);
        assert_eq!(
            s.control,
            ControlShape {
                ifs: 1,
                fors: 1,
                switches: 1,
                returns: 2
            }
        );
        assert!(s.words.contains_key("fetch"));
        assert!(!s.words.contains_key("self"));
        assert!(!s.words.contains_key("if"));
    }

    #[test]
    fn objc_skeleton() {
        let s = sk(
            Lang::ObjC,
            r#"{ NSString *s = @"packId"; [self.api fetch:id done:^(NSArray *r) { [self reload]; }];
                 if (x == nil) { return; } BOOL ok = YES; NSLog(@"x"); [[Foo alloc] initWithName:s]; }"#,
            &[
                param("loadCardsWithId", "id", "NSString *"),
                param("error", "error", "NSError **"),
                param("completion", "completion", "void (^)(void)"),
            ],
        );
        for sel in [
            "fetch:done:",
            "reload",
            "alloc",
            "initWithName:",
            "NSLog(_:)",
        ] {
            assert!(s.selectors.contains(sel), "{sel} in {:?}", s.selectors);
        }
        assert!(s.string_literals.contains("packId"));
        assert!(s.types.contains("String"));
        assert!(s.types.contains("Array"));
        assert!(s.types.contains("Bool"));
        assert!(s.types.contains("Foo"));
        assert!(!s.types.contains("NSLog"));
        assert!(!s.types.contains("YES"));
        assert!(s.words.contains_key("true"));
        assert!(!s.words.contains_key("nil"));
        assert!(!s.words.contains_key("ns"));
        assert_eq!(s.param_count, 1);
    }

    #[test]
    fn no_body_keeps_only_the_parameter_count() {
        let s = build(Lang::Swift, b"", None, &[param("a", "a", "Int")]);
        assert_eq!(s.param_count, 1);
        assert!(s.selectors.is_empty() && s.words.is_empty());
    }
}
