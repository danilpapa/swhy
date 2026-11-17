//! SwiftSyntax fallback: the helper `swhy-swiftsyntax` (Swift CLI in
//! `tools/swhy-swiftsyntax`) for Swift files where tree-sitter reports an
//! error.
//!
//! docs/TZ.md, «Риски и запасные варианты»: «Вспомогательная утилита на
//! SwiftSyntax (`swhy-swiftsyntax`, Swift CLI), которую ядро вызывает как
//! процесс и получает JSON символов. Только для файлов с ошибками». The risk
//! fired at E2 (docs/decisions.md ADR-15). The helper reports declarations
//! and statements with byte ranges in the same shape as the tree-sitter
//! front-end; keys, hashes, anchors and skeletons are then built by the same
//! code ([`super::symbols`]).

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::Deserialize;

use super::{RawParam, RawStatement, RawSymbol};
use crate::model::{PathStep, SymbolKind};

/// Environment variable with the path of the helper binary.
pub const ENV: &str = "SWHY_SWIFTSYNTAX";

/// Name of the helper binary.
pub const BINARY: &str = "swhy-swiftsyntax";

/// The helper: `$SWHY_SWIFTSYNTAX`, or `swhy-swiftsyntax` next to the
/// current executable. `None` when neither exists.
pub fn discover() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(ENV) {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    let exe = std::env::current_exe().ok()?;
    let sibling = exe.parent()?.join(BINARY);
    sibling.is_file().then_some(sibling)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HelperParam {
    label: String,
    name: String,
    #[serde(rename = "type")]
    type_text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HelperStatement {
    path: Vec<PathStep>,
    range: [usize; 2],
    compound: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HelperSymbol {
    container: Vec<String>,
    name: String,
    kind: SymbolKind,
    range: [usize; 2],
    signature: Vec<[usize; 2]>,
    body: Option<[usize; 2]>,
    params: Vec<HelperParam>,
    decl_only: bool,
    in_extension: bool,
    conditional: Vec<String>,
    degraded: bool,
    statements: Vec<HelperStatement>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HelperOutput {
    has_error: bool,
    symbols: Vec<HelperSymbol>,
}

/// Declarations reported by the helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub symbols: Vec<RawSymbol>,
    /// SwiftSyntax found an error in the file.
    pub has_error: bool,
}

fn check(r: [usize; 2], len: usize) -> Result<std::ops::Range<usize>, String> {
    if r[0] <= r[1] && r[1] <= len {
        Ok(r[0]..r[1])
    } else {
        Err(format!("range {}..{} outside 0..{len}", r[0], r[1]))
    }
}

/// Converts the helper's JSON for a source of `len` bytes.
pub fn convert(json: &[u8], len: usize) -> Result<Output, String> {
    let out: HelperOutput =
        serde_json::from_slice(json).map_err(|e| format!("bad helper output: {e}"))?;
    let mut symbols = Vec::with_capacity(out.symbols.len());
    for s in out.symbols {
        symbols.push(RawSymbol {
            container: s.container,
            name: s.name,
            kind: s.kind,
            range: check(s.range, len)?,
            signature: s
                .signature
                .into_iter()
                .map(|r| check(r, len))
                .collect::<Result<_, _>>()?,
            body: s.body.map(|r| check(r, len)).transpose()?,
            params: s
                .params
                .into_iter()
                .map(|p| RawParam {
                    label: p.label,
                    name: p.name,
                    type_text: p.type_text,
                })
                .collect(),
            decl_only: s.decl_only,
            in_extension: s.in_extension,
            conditional: s.conditional,
            degraded: s.degraded,
            statements: s
                .statements
                .into_iter()
                .map(|st| {
                    Ok(RawStatement {
                        path: st.path,
                        range: check(st.range, len)?,
                        compound: st.compound,
                    })
                })
                .collect::<Result<_, String>>()?,
        });
    }
    Ok(Output {
        symbols,
        has_error: out.has_error,
    })
}

/// Runs the helper on `src`: source on stdin, JSON on stdout.
pub fn run(helper: &Path, src: &[u8]) -> Result<Output, String> {
    let mut child = Command::new(helper)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", helper.display()))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let input = src.to_vec();
    // Write in a thread: a large file would fill the pipe while the helper
    // writes its output.
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let mut stdout = Vec::new();
    child
        .stdout
        .take()
        .ok_or("no stdout")?
        .read_to_end(&mut stdout)
        .map_err(|e| e.to_string())?;
    let mut stderr = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut stderr);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    writer
        .join()
        .map_err(|_| "writer thread panicked".to_string())?
        .map_err(|e| format!("writing to the helper: {e}"))?;
    if !status.success() {
        return Err(format!("{status}: {}", stderr.trim()));
    }
    convert(&stdout, src.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_the_helper_json() {
        let json = br##"{"has_error":false,"symbols":[{"body":[10,12],"conditional":["#if DEBUG"],
            "container":["A"],"decl_only":false,"degraded":false,"in_extension":true,"kind":"method",
            "name":"f(_:)","params":[{"label":"_","name":"x","type":"Int"}],"range":[0,12],
            "signature":[[0,10]],"statements":[{"compound":false,"path":["body",{"stmt":0}],"range":[10,11]}]}]}"##;
        let out = convert(json, 20).unwrap();
        assert!(!out.has_error);
        let s = &out.symbols[0];
        assert_eq!(s.container, vec!["A"]);
        assert_eq!(s.kind, SymbolKind::Method);
        assert_eq!(s.body, Some(10..12));
        assert_eq!(
            s.statements[0].path,
            vec![PathStep::Body, PathStep::Stmt(0)]
        );
        assert_eq!(s.params[0].label, "_");
        assert!(s.in_extension);
    }

    #[test]
    fn rejects_ranges_outside_the_source_and_bad_json() {
        let json = br#"{"has_error":false,"symbols":[{"body":null,"conditional":[],"container":[],
            "decl_only":false,"degraded":false,"in_extension":false,"kind":"function","name":"f()",
            "params":[],"range":[0,99],"signature":[[0,99]],"statements":[]}]}"#;
        assert!(convert(json, 20).unwrap_err().contains("outside"));
        assert!(convert(b"not json", 20).is_err());
    }

    #[test]
    fn a_missing_helper_is_an_error_not_a_panic() {
        let err = run(Path::new("/nonexistent/swhy-swiftsyntax"), b"func f() {}").unwrap_err();
        assert!(err.contains("/nonexistent/swhy-swiftsyntax"));
    }
}
