//! The `swhy/1` response (docs/TZ.md, «Интерфейсы»).
//!
//! E3 fills the fields that the line-range history v0 knows: the top-level
//! keys of the `compact` format in the order of the specification, events
//! with `date`, `commit`, `type`, `kind`, `lines`, and the renames the history
//! went through in `moves`. Fields that later stages compute are present and
//! empty (`protected_lines`, `skipped`, `truncated`); optional event fields
//! (`task`, `title`, `summary`, `caused`) are omitted, as in the example of
//! the specification. The token budget and the `full` format come with E14.

use serde::{Deserialize, Serialize};

use crate::model::CommitType;

/// Value of the `schema` key.
pub const SCHEMA: &str = "swhy/1";

/// Kind of a text-level event of the v0 history (a subset of
/// [`crate::model::EventKind`] with the same spelling).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKindOut {
    /// The touched lines appeared in this commit.
    Introduced,
    /// The commit changed or removed some of the lines.
    BodyChanged,
}

/// One event of `events`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EventOut {
    pub date: String,
    pub commit: String,
    #[serde(rename = "type")]
    pub commit_type: CommitType,
    pub kind: EventKindOut,
    /// Requested lines touched by the commit.
    pub lines: Vec<u32>,
}

/// Kind of an entry of `moves`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveKind {
    MovedFile,
}

/// One entry of `moves`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MoveOut {
    pub date: String,
    pub commit: String,
    pub kind: MoveKind,
    pub from: String,
    pub to: String,
}

/// `skipped`: technical commits that are counted, not listed (E6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Skipped {
    pub formatting: u32,
    pub moves: u32,
}

/// A successful answer, format `compact`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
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
    /// Filled in at E10.
    pub protected_lines: Vec<serde_json::Value>,
    pub skipped: Skipped,
    /// What the budget cut (E14); `null` when nothing.
    pub truncated: Option<String>,
    pub warnings: Vec<String>,
}

/// Error codes of the specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRange,
    NotTracked,
    NotARepo,
    UnsupportedLanguage,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: ErrorCode,
    pub message: String,
}

/// `{"schema":"swhy/1","error":{"code":…,"message":…}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorResponse {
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

/// What [`crate::query::query`] returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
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
                lines: vec![2],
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
