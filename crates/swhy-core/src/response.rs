//! The `swhy/1` response (docs/TZ.md, «Интерфейсы»).
//!
//! The types below are the whole `compact` format of the specification: the
//! top-level keys in its order, events, moves, protected lines and the error
//! answer. Their JSON Schema is generated from these types
//! ([`crate::schema`]) and kept in `docs/schema/swhy-1.schema.json`; a test
//! fails when the two differ, so the format changes only together with the
//! schema and the snapshot tests («Постоянные правила»). Optional keys of the
//! example (`task`, `title`, `summary`, `caused`, `to`, `confidence`) are
//! omitted when absent.
//!
//! E3 fills what the line-range history v0 knows: events with `date`,
//! `commit`, `type`, `kind`, `lines` and, when a revision could not be read,
//! `"confidence": "low"`; renames of the file in `moves`. Fields that later
//! stages compute are present and empty (`protected_lines`, `skipped`,
//! `truncated`). The token budget and the `full` format come with E14.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{CommitType, Confidence, TestStrength};

/// Value of the `schema` key.
pub const SCHEMA: &str = "swhy/1";

/// Kind of an event: the variants of `EventKind` of the data model, same
/// spelling. The line history v0 gives `introduced` (the touched lines
/// appeared in the commit) and `body_changed` (the commit changed or removed
/// some of them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventKindOut {
    Introduced,
    BodyChanged,
    SignatureChanged,
    Renamed,
    MovedFile,
    MovedModule,
    CrossLanguage,
    Split,
    FormatOnly,
    Removed,
}

/// One event of `events`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct EventOut {
    /// Author date, `YYYY-MM-DD`.
    pub date: String,
    /// Abbreviated SHA of the commit.
    pub commit: String,
    #[serde(rename = "type")]
    pub commit_type: CommitType,
    pub kind: EventKindOut,
    /// Key of the task of the commit (E8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub task: Option<String>,
    /// Title of the task (E8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub title: Option<String>,
    /// Summary of the task, at most 160 characters (E8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub summary: Option<String>,
    /// Requested lines touched by the commit.
    pub lines: Vec<u32>,
    /// Tasks of the bugs this change caused (E11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caused: Vec<String>,
    /// Absent when the event is certain; `low` when it rests on a revision
    /// or a file that could not be read or parsed (the reason is in
    /// `warnings`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Confidence")]
    pub confidence: Option<Confidence>,
}

/// Kind of an entry of `moves`: `moved_file` — the file was renamed or
/// moved, `from` and `to` are paths; `moved_module` — the code moved to
/// another module, `from` and `to` are modules (E5); `cross_language` — the
/// code was rewritten from Objective-C to Swift, `from` is the old file (E9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MoveKind {
    MovedFile,
    MovedModule,
    CrossLanguage,
}

/// One entry of `moves`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct MoveOut {
    /// Author date of the commit of the move, `YYYY-MM-DD`.
    pub date: String,
    pub kind: MoveKind,
    pub from: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub to: Option<String>,
    /// Absent when the move is certain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Confidence")]
    pub confidence: Option<Confidence>,
}

/// A test linked to a protected line (E12).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct TestOut {
    pub id: String,
    pub strength: TestStrength,
    /// Command that runs the test.
    pub run: String,
}

/// One entry of `protected_lines` (E10).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ProtectedLineOut {
    pub line: u32,
    /// Task of the bug the line protects against.
    pub protects: String,
    pub reason: String,
    /// Tasks of earlier breakages of the line (E11).
    pub broke_before: Vec<String>,
    pub tests: Vec<TestOut>,
}

/// `skipped`: technical commits that are counted, not listed (E6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct Skipped {
    pub formatting: u32,
    pub moves: u32,
}

/// A successful answer, format `compact`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct History {
    /// Always `swhy/1`.
    #[schemars(extend("const" = "swhy/1"))]
    pub schema: String,
    /// Path relative to the repository root.
    pub file: String,
    /// Requested lines, 1-based, inclusive.
    pub lines: [u32; 2],
    /// The start commit, abbreviated.
    pub rev: String,
    /// Keys of the innermost symbols that overlap the lines.
    pub symbols: Vec<String>,
    /// Oldest first.
    pub events: Vec<EventOut>,
    /// Oldest first.
    pub moves: Vec<MoveOut>,
    /// By line number; filled in at E10.
    pub protected_lines: Vec<ProtectedLineOut>,
    pub skipped: Skipped,
    /// What the budget cut (E14); `null` when nothing.
    pub truncated: Option<String>,
    pub warnings: Vec<String>,
}

/// Error codes of the specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRange,
    NotTracked,
    NotARepo,
    UnsupportedLanguage,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ErrorBody {
    pub code: ErrorCode,
    pub message: String,
}

/// `{"schema":"swhy/1","error":{"code":…,"message":…}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ErrorResponse {
    /// Always `swhy/1`.
    #[schemars(extend("const" = "swhy/1"))]
    pub schema: String,
    pub error: ErrorBody,
}

impl ErrorResponse {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            schema: SCHEMA.to_string(),
            error: ErrorBody {
                code,
                message: message.into(),
            },
        }
    }
}

/// An answer of `swhy`, format `compact`: the history of lines or an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
#[schemars(title = "swhy/1")]
pub enum Response {
    History(History),
    Error(ErrorResponse),
}

impl Response {
    /// The JSON text of the answer: one line, keys in declaration order.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("the response serialises")
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Response::Error(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_has_the_shape_of_the_specification() {
        let r = Response::Error(ErrorResponse::new(ErrorCode::NotTracked, "…"));
        assert_eq!(
            r.to_json(),
            r#"{"schema":"swhy/1","error":{"code":"not_tracked","message":"…"}}"#
        );
        for (code, text) in [
            (ErrorCode::BadRange, "bad_range"),
            (ErrorCode::NotTracked, "not_tracked"),
            (ErrorCode::NotARepo, "not_a_repo"),
            (ErrorCode::UnsupportedLanguage, "unsupported_language"),
            (ErrorCode::Internal, "internal"),
        ] {
            assert_eq!(serde_json::to_value(code).unwrap(), text);
        }
    }

    #[test]
    fn top_level_keys_in_the_order_of_the_specification() {
        let h = History {
            schema: SCHEMA.into(),
            file: "A.swift".into(),
            lines: [1, 2],
            rev: "abcdef0".into(),
            symbols: vec![],
            events: vec![EventOut {
                date: "2024-01-10".into(),
                commit: "1234567".into(),
                commit_type: CommitType::Unknown,
                kind: EventKindOut::BodyChanged,
                task: None,
                title: None,
                summary: None,
                lines: vec![2],
                caused: vec![],
                confidence: None,
            }],
            moves: vec![],
            protected_lines: vec![],
            skipped: Skipped::default(),
            truncated: None,
            warnings: vec![],
        };
        assert_eq!(
            Response::History(h).to_json(),
            concat!(
                r#"{"schema":"swhy/1","file":"A.swift","lines":[1,2],"rev":"abcdef0","symbols":[],"#,
                r#""events":[{"date":"2024-01-10","commit":"1234567","type":"unknown","kind":"body_changed","lines":[2]}],"#,
                r#""moves":[],"protected_lines":[],"skipped":{"formatting":0,"moves":0},"truncated":null,"warnings":[]}"#
            )
        );
    }
}
