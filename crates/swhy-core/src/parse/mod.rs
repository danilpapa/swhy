//! Parsing of Swift and Objective-C files into symbols (E2).
//!
//! Two front-ends find declarations and statements: tree-sitter
//! ([`swift`], [`objc`]) and, for Swift files where tree-sitter reports an
//! error, the SwiftSyntax helper `swhy-swiftsyntax` ([`swiftsyntax`],
//! docs/decisions.md ADR-15). Both produce [`RawSymbol`]s: names and byte
//! ranges. Everything derived from the text — keys, hashes, anchors,
//! skeletons — is computed once in [`symbols`] from those ranges, so it does
//! not depend on the front-end.

pub mod canon;
pub mod objc;
pub mod objc_prepass;
pub mod skeleton;
pub mod swift;
pub mod swiftsyntax;
pub mod symbols;

use std::{ops::Range, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{Anchor, Lang, PathStep, SymbolKind, SymbolSnapshot};

pub use symbols::disambiguate;

/// Version of the parser output. Part of the key of the `parse` cache table:
/// any change of what [`Parser::parse`] returns must increase it.
pub const PARSER_VERSION: u32 = 2;

/// Language of a path by its extension: `.swift` — Swift; `.m`, `.h`, `.mm`
/// — Objective-C (docs/TZ.md: «`.mm` — только как ObjC», «`.h` разбирать
/// грамматикой ObjC»). Other files are not parsed.
pub fn lang_for_path(path: &str) -> Option<Lang> {
    let ext = path.rsplit_once('.').map(|(_, e)| e)?;
    match ext {
        "swift" => Some(Lang::Swift),
        "m" | "h" | "mm" => Some(Lang::ObjC),
        _ => None,
    }
}

/// Which parser produced the symbols of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frontend {
    TreeSitter,
    SwiftSyntax,
}

/// A statement inside a symbol: its anchor and, for display, its lines.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StatementAnchor {
    pub anchor: Anchor,
    /// 1-based, inclusive.
    pub lines: (u32, u32),
}

/// A symbol of one file with what E2 adds to [`SymbolSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParsedSymbol {
    /// `snapshot.key` carries the `#n` suffix of namesakes.
    pub snapshot: SymbolSnapshot,
    /// The key without the `#n` suffix.
    pub base_key: String,
    /// Declaration without a body: an ObjC `@interface` / `@protocol` member,
    /// a Swift protocol requirement. Namesakes are numbered separately for
    /// declarations and definitions (docs/decisions.md ADR-16).
    pub decl_only: bool,
    /// The symbol is a member of an `extension` (Swift) or a category or
    /// class extension (ObjC).
    pub in_extension: bool,
    /// Conditional compilation: one entry per enclosing `#if` branch, outer
    /// first, for example `["#if DEBUG"]` or `["#if DEBUG / #else"]`.
    pub conditional: Vec<String>,
    /// The parser reported an error inside the symbol (`node.has_error()`);
    /// E7 falls back to LHDiff for it.
    pub degraded: bool,
    /// Byte range of the declaration in the file.
    pub bytes: (u32, u32),
    /// Normalised signature text (the input of `signature_hash`).
    pub signature_text: String,
    /// Original spelling for E6 comparison, including inline comments.
    pub declaration: String,
    /// Normalised body text (the input of `body_hash`).
    pub body_text: String,
    /// Anchors of the statements of the body, in source order.
    pub anchors: Vec<StatementAnchor>,
}

/// Result of parsing one file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParsedFile {
    pub path: String,
    pub lang: Lang,
    pub frontend: Frontend,
    /// tree-sitter found an error (`ERROR` or `MISSING` node) in the file.
    pub tree_sitter_error: bool,
    /// The parse the symbols come from has an error: tree-sitter's verdict,
    /// or the helper's when the fallback was used.
    pub has_error: bool,
    /// Symbols in source order.
    pub symbols: Vec<ParsedSymbol>,
    /// Parse problems that did not stop parsing (C8 of the checklist).
    pub warnings: Vec<String>,
}

impl ParsedFile {
    /// Moves the file to `path`: the same blob at another path has the same
    /// symbols. Used by the cache, which is keyed by blob OID.
    pub fn set_path(&mut self, path: &str) {
        self.path = path.to_string();
        for symbol in &mut self.symbols {
            symbol.snapshot.path = path.to_string();
        }
    }
}

/// A statement found by a front-end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawStatement {
    pub path: Vec<PathStep>,
    pub range: Range<usize>,
    /// The statement has nested blocks; only its first line is shown as
    /// `raw_text`.
    pub compound: bool,
}

/// A parameter found by a front-end (for the skeleton's parameter count).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawParam {
    /// External label (Swift) or selector piece (ObjC).
    pub label: String,
    /// Internal name.
    pub name: String,
    /// Type as written.
    pub type_text: String,
}

/// A declaration found by a front-end: names and byte ranges only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSymbol {
    /// Enclosing types, outer first. Empty for a global symbol.
    pub container: Vec<String>,
    /// Last part of the key: `load(id:completion:)`, `isEmpty`, `deinit`,
    /// `-loadCardsWithId:completion:`, `CardViewModel` for a type.
    pub name: String,
    pub kind: SymbolKind,
    pub range: Range<usize>,
    /// Ranges that make up the signature.
    pub signature: Vec<Range<usize>>,
    /// Body range, if the declaration has one.
    pub body: Option<Range<usize>>,
    pub params: Vec<RawParam>,
    pub decl_only: bool,
    pub in_extension: bool,
    pub conditional: Vec<String>,
    pub degraded: bool,
    pub statements: Vec<RawStatement>,
}

/// Parser of Swift and Objective-C files. Holds the tree-sitter parsers, so
/// one instance should be reused for many files.
pub struct Parser {
    swift: tree_sitter::Parser,
    objc: tree_sitter::Parser,
    fallback: Option<PathBuf>,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    /// tree-sitter only, without the SwiftSyntax fallback.
    ///
    /// # Panics
    ///
    /// When a grammar has an ABI the `tree-sitter` crate does not support
    /// (a build problem, covered by the tests).
    pub fn new() -> Self {
        let mut swift = tree_sitter::Parser::new();
        let lang: tree_sitter::Language = tree_sitter_swift::LANGUAGE.into();
        swift
            .set_language(&lang)
            .expect("tree-sitter-swift ABI is supported by tree-sitter");
        let mut objc = tree_sitter::Parser::new();
        let lang: tree_sitter::Language = tree_sitter_objc::LANGUAGE.into();
        objc.set_language(&lang)
            .expect("tree-sitter-objc ABI is supported by tree-sitter");
        Self {
            swift,
            objc,
            fallback: None,
        }
    }

    /// With the SwiftSyntax helper at `helper` for Swift files where
    /// tree-sitter reports an error.
    pub fn with_fallback(helper: PathBuf) -> Self {
        Self {
            fallback: Some(helper),
            ..Self::new()
        }
    }

    /// With the helper found by [`swiftsyntax::discover`], if any.
    pub fn from_env() -> Self {
        Self {
            fallback: swiftsyntax::discover(),
            ..Self::new()
        }
    }

    /// The helper used for Swift files with errors, if any.
    pub fn fallback(&self) -> Option<&PathBuf> {
        self.fallback.as_ref()
    }

    /// Parses one file. Never fails: problems are reported in
    /// [`ParsedFile::warnings`] and [`ParsedSymbol::degraded`]. Namesakes are
    /// numbered within the file; [`disambiguate`] renumbers them over a whole
    /// revision.
    ///
    /// Files whose language [`lang_for_path`] does not know are parsed as
    /// Swift.
    pub fn parse(&mut self, path: &str, src: &[u8]) -> ParsedFile {
        self.parse_impl(path, src, true)
    }

    /// E4 needs declarations, hashes and signatures, but never statement anchors.
    /// This projection is not written to the E2 parse cache.
    pub(crate) fn parse_for_history(&mut self, path: &str, src: &[u8]) -> ParsedFile {
        self.parse_impl(path, src, false)
    }

    fn parse_impl(&mut self, path: &str, src: &[u8], statements: bool) -> ParsedFile {
        let lang = lang_for_path(path).unwrap_or(Lang::Swift);
        let mut warnings = Vec::new();
        let mut syntax = None;
        let (mut raw, tree_sitter_error, frontend, has_error) = match lang {
            Lang::Swift => {
                let (raw, error, tree) = swift::parse(&mut self.swift, src, statements);
                syntax = tree;
                match (&self.fallback, error) {
                    (Some(helper), true) => match swiftsyntax::run(helper, src) {
                        Ok(out) => (out.symbols, true, Frontend::SwiftSyntax, out.has_error),
                        Err(problem) => {
                            warnings.push(format!("swiftsyntax_failed: {problem}"));
                            (raw, true, Frontend::TreeSitter, true)
                        }
                    },
                    _ => (raw, error, Frontend::TreeSitter, error),
                }
            }
            Lang::ObjC => {
                let prepared = objc_prepass::prepass(src);
                let (raw, error) = objc::parse(&mut self.objc, &prepared);
                (raw, error, Frontend::TreeSitter, error)
            }
        };
        if has_error {
            warnings.push("parse_error: the file has syntax errors".to_string());
        }
        if !statements {
            for symbol in &mut raw {
                symbol.statements.clear();
            }
        }
        let symbols = symbols::build(lang, path, src, raw, syntax.as_ref());
        let mut file = ParsedFile {
            path: path.to_string(),
            lang,
            frontend,
            tree_sitter_error,
            has_error,
            symbols,
            warnings,
        };
        disambiguate(std::slice::from_mut(&mut file));
        file
    }
}

impl Parser {
    /// Parses a Swift file with the SwiftSyntax helper regardless of what
    /// tree-sitter says. Used to compare the two front-ends (eval of E2).
    pub fn parse_with_helper(&self, path: &str, src: &[u8]) -> Result<ParsedFile, String> {
        let helper = self.fallback.as_ref().ok_or("no SwiftSyntax helper")?;
        let out = swiftsyntax::run(helper, src)?;
        let symbols = symbols::build(Lang::Swift, path, src, out.symbols, Some(&canon::tree(src)));
        let mut file = ParsedFile {
            path: path.to_string(),
            lang: Lang::Swift,
            frontend: Frontend::SwiftSyntax,
            tree_sitter_error: false,
            has_error: out.has_error,
            symbols,
            warnings: Vec::new(),
        };
        disambiguate(std::slice::from_mut(&mut file));
        Ok(file)
    }
}

/// Parses one file with tree-sitter only. Shorthand for
/// `Parser::new().parse(path, src)`.
pub fn parse_source(path: &str, src: &[u8]) -> ParsedFile {
    Parser::new().parse(path, src)
}

/// Converts a byte offset to a 1-based line number.
pub(crate) struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    pub(crate) fn new(src: &[u8]) -> Self {
        let mut starts = vec![0];
        starts.extend(
            src.iter()
                .enumerate()
                .filter(|(_, b)| **b == b'\n')
                .map(|(i, _)| i + 1),
        );
        Self { starts }
    }

    /// Line of the byte at `offset`.
    pub(crate) fn line(&self, offset: usize) -> u32 {
        let line = match self.starts.binary_search(&offset) {
            Ok(i) => i + 1,
            Err(i) => i,
        };
        u32::try_from(line).unwrap_or(u32::MAX)
    }

    /// Lines of a non-empty byte range, inclusive. The last byte is
    /// `end - 1`.
    pub(crate) fn lines(&self, range: &Range<usize>) -> (u32, u32) {
        let last = if range.end > range.start {
            range.end - 1
        } else {
            range.start
        };
        (self.line(range.start), self.line(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_by_extension() {
        assert_eq!(lang_for_path("A/B.swift"), Some(Lang::Swift));
        assert_eq!(lang_for_path("A/B.m"), Some(Lang::ObjC));
        assert_eq!(lang_for_path("A/B.h"), Some(Lang::ObjC));
        assert_eq!(lang_for_path("A/B.mm"), Some(Lang::ObjC));
        assert_eq!(lang_for_path("A/B.c"), None);
        assert_eq!(lang_for_path("Makefile"), None);
    }

    #[test]
    fn line_index() {
        let idx = LineIndex::new(b"ab\ncd\n\nef");
        assert_eq!(idx.line(0), 1);
        assert_eq!(idx.line(2), 1);
        assert_eq!(idx.line(3), 2);
        assert_eq!(idx.line(6), 3);
        assert_eq!(idx.line(7), 4);
        assert_eq!(idx.lines(&(0..6)), (1, 2));
        assert_eq!(idx.lines(&(3..5)), (2, 2));
    }
}

#[cfg(test)]
mod history_projection_tests {
    use super::*;

    #[test]
    fn history_projection_preserves_every_field_except_unused_statement_anchors() {
        let root = fixtures::build("fx-parse");
        let files = fixtures::git(&root, &["ls-files"]);
        let mut anchors = 0;
        for path in files.lines().filter(|p| lang_for_path(p).is_some()) {
            let src = std::fs::read(root.join(path)).unwrap();
            let mut parser = Parser::new();
            let mut full = parser.parse(path, &src);
            for symbol in &mut full.symbols {
                anchors += symbol.anchors.len();
                symbol.anchors.clear();
            }
            assert_eq!(parser.parse_for_history(path, &src), full, "{path}");
        }
        assert!(anchors > 0);
    }
}
