//! JSON Schema of the `swhy/1` answer (docs/TZ.md, «Постоянные правила»:
//! «Формат ответа … меняется только вместе с JSON-схемой, версией `schema` и
//! snapshot-тестами»).
//!
//! The schema is generated from the types of [`crate::response`] (schemars,
//! draft 2020-12, the serialisation contract: a key that is skipped when
//! empty is optional, every other key is required; no unknown keys). It is
//! kept in the repository as [`SCHEMA_PATH`]; a test compares the file with
//! the generated schema, so any change of the format shows up as a change of
//! that file, next to the change of the snapshot tests.
//!
//! [`validate`] checks a JSON value against the schema. It knows exactly the
//! keywords the generated schema uses and rejects a schema with any other
//! keyword, so nothing in the schema is silently ignored.

use serde_json::Value;

use crate::response::Response;

/// Path of the schema file, relative to the root of the repository.
pub const SCHEMA_PATH: &str = "docs/schema/swhy-1.schema.json";

/// The JSON Schema of [`Response`], as a JSON value.
pub fn response_schema() -> Value {
    let schema = schemars::generate::SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<Response>();
    serde_json::to_value(schema).expect("a schema is JSON")
}

/// The text of the schema file: pretty-printed, keys sorted, final newline.
pub fn response_schema_text() -> String {
    let mut text = serde_json::to_string_pretty(&response_schema()).expect("a schema serialises");
    text.push('\n');
    text
}

/// Checks `instance` against the schema of [`Response`].
pub fn validate_response(instance: &Value) -> Result<(), Vec<String>> {
    validate(&response_schema(), instance)
}

/// Checks `instance` against `schema` (a root schema with `$defs`). Returns
/// every violation with its JSON pointer; an unsupported keyword in the
/// schema is a violation too.
pub fn validate(schema: &Value, instance: &Value) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    check(schema, schema, instance, "", &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Keywords that only describe and never constrain.
const ANNOTATIONS: [&str; 5] = ["$schema", "$id", "title", "description", "default"];

fn type_matches(name: &str, v: &Value) -> bool {
    match name {
        "null" => v.is_null(),
        "boolean" => v.is_boolean(),
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        _ => false,
    }
}

fn check(root: &Value, schema: &Value, v: &Value, at: &str, errors: &mut Vec<String>) {
    let map = match schema {
        Value::Bool(true) => return,
        Value::Bool(false) => {
            errors.push(format!("{at}: no value is allowed"));
            return;
        }
        Value::Object(map) => map,
        other => {
            errors.push(format!("{at}: schema is not an object: {other}"));
            return;
        }
    };
    for (key, rule) in map {
        match key.as_str() {
            k if ANNOTATIONS.contains(&k) => {}
            "$defs" => {}
            "$ref" => match rule
                .as_str()
                .and_then(|r| r.strip_prefix("#/$defs/"))
                .and_then(|name| root.get("$defs")?.get(name))
            {
                Some(target) => check(root, target, v, at, errors),
                None => errors.push(format!("{at}: unresolved $ref {rule}")),
            },
            "type" => {
                let names: Vec<&str> = match rule {
                    Value::String(s) => vec![s.as_str()],
                    Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
                    _ => Vec::new(),
                };
                if !names.iter().any(|n| type_matches(n, v)) {
                    errors.push(format!("{at}: {v} is not of type {rule}"));
                }
            }
            "const" => {
                if v != rule {
                    errors.push(format!("{at}: {v} is not {rule}"));
                }
            }
            "enum" => {
                if !rule.as_array().is_some_and(|a| a.contains(v)) {
                    errors.push(format!("{at}: {v} is not one of {rule}"));
                }
            }
            "format" => match rule.as_str() {
                Some("uint32") => {
                    if v.is_number() && v.as_u64().is_none_or(|n| n > u64::from(u32::MAX)) {
                        errors.push(format!("{at}: {v} is not a uint32"));
                    }
                }
                _ => errors.push(format!("{at}: unsupported format {rule}")),
            },
            "minimum" => {
                if let (Some(n), Some(min)) = (v.as_f64(), rule.as_f64())
                    && n < min
                {
                    errors.push(format!("{at}: {v} < {rule}"));
                }
            }
            "maximum" => {
                if let (Some(n), Some(max)) = (v.as_f64(), rule.as_f64())
                    && n > max
                {
                    errors.push(format!("{at}: {v} > {rule}"));
                }
            }
            "minItems" | "maxItems" => {
                if let (Some(a), Some(limit)) = (v.as_array(), rule.as_u64()) {
                    let n = a.len() as u64;
                    if (key == "minItems" && n < limit) || (key == "maxItems" && n > limit) {
                        errors.push(format!("{at}: {n} items, {key} {limit}"));
                    }
                }
            }
            "items" => {
                if let Some(a) = v.as_array() {
                    for (i, item) in a.iter().enumerate() {
                        check(root, rule, item, &format!("{at}/{i}"), errors);
                    }
                }
            }
            "properties" => {
                if let (Some(obj), Some(props)) = (v.as_object(), rule.as_object()) {
                    for (name, sub) in props {
                        if let Some(value) = obj.get(name) {
                            check(root, sub, value, &format!("{at}/{name}"), errors);
                        }
                    }
                }
            }
            "required" => {
                if let Some(obj) = v.as_object() {
                    for name in rule.as_array().into_iter().flatten() {
                        if let Some(name) = name.as_str()
                            && !obj.contains_key(name)
                        {
                            errors.push(format!("{at}: missing key {name:?}"));
                        }
                    }
                }
            }
            "additionalProperties" => {
                if let Some(obj) = v.as_object() {
                    let known = map.get("properties").and_then(Value::as_object);
                    for (name, value) in obj {
                        if !known.is_some_and(|k| k.contains_key(name)) {
                            check(root, rule, value, &format!("{at}/{name}"), errors);
                        }
                    }
                }
            }
            "anyOf" | "oneOf" => {
                let branches = rule.as_array().map(Vec::as_slice).unwrap_or_default();
                let passing = branches
                    .iter()
                    .filter(|b| {
                        let mut sub = Vec::new();
                        check(root, b, v, at, &mut sub);
                        sub.is_empty()
                    })
                    .count();
                let ok = if key == "anyOf" {
                    passing >= 1
                } else {
                    passing == 1
                };
                if !ok {
                    errors.push(format!(
                        "{at}: {passing} of {} branches of {key} match",
                        branches.len()
                    ));
                }
            }
            other => errors.push(format!("{at}: unsupported keyword {other:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        model::{CommitType, Confidence, TestStrength},
        response::{
            ErrorCode, ErrorResponse, EventKindOut, EventOut, History, MoveKind, MoveOut,
            ProtectedLineOut, SCHEMA, Skipped, TestOut,
        },
    };

    fn repo_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The schema file is the schema of the types. To regenerate it after a
    /// deliberate change of the format: `SWHY_UPDATE_SCHEMA=1 cargo test`.
    #[test]
    fn the_schema_file_is_the_schema_of_the_response_types() {
        let path = repo_root().join(SCHEMA_PATH);
        let generated = response_schema_text();
        if std::env::var_os("SWHY_UPDATE_SCHEMA").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &generated).unwrap();
        }
        let stored =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            stored, generated,
            "{SCHEMA_PATH} differs from the response types; the format changes only with the \
             schema: SWHY_UPDATE_SCHEMA=1 cargo test"
        );
    }

    fn event() -> EventOut {
        EventOut {
            date: "2025-10-02".into(),
            commit: "9c0d77e".into(),
            commit_type: CommitType::Unknown,
            kind: EventKindOut::BodyChanged,
            task: None,
            title: None,
            summary: None,
            lines: vec![51, 52],
            caused: vec![],
            diff: None,
            confidence: None,
        }
    }

    fn history() -> History {
        History {
            schema: SCHEMA.into(),
            file: "Cards/CardViewModel.swift".into(),
            lines: [42, 58],
            rev: "a1b2c3d".into(),
            symbols: vec!["swift:CardViewModel.reloadCards()".into()],
            events: vec![event()],
            moves: vec![MoveOut {
                date: "2025-02-03".into(),
                kind: MoveKind::MovedFile,
                from: "App/CardViewModel.swift".into(),
                to: Some("Cards/CardViewModel.swift".into()),
                confidence: None,
            }],
            protected_lines: vec![],
            skipped: Skipped::default(),
            truncated: None,
            warnings: vec![],
        }
    }

    fn to_value(r: Response) -> Value {
        serde_json::from_str(&r.to_json()).unwrap()
    }

    #[test]
    fn answers_of_every_shape_match_the_schema() {
        let schema = response_schema();
        // What E3 gives.
        assert_eq!(
            validate(&schema, &to_value(Response::History(history()))),
            Ok(())
        );
        // Every optional key of the specification filled in.
        let mut full = history();
        full.events[0] = EventOut {
            commit_type: CommitType::Bugfix,
            task: Some("IOS-7325".into()),
            title: Some("Fixes UI Bugs on feature 7325".into()),
            summary: Some("Список карт мигал при обновлении".into()),
            caused: vec!["IOS-7391".into()],
            confidence: Some(Confidence::Low),
            ..event()
        };
        full.moves.push(MoveOut {
            date: "2024-06-11".into(),
            kind: MoveKind::CrossLanguage,
            from: "Legacy/CardsController.m".into(),
            to: None,
            confidence: Some(Confidence::Medium),
        });
        full.protected_lines = vec![ProtectedLineOut {
            line: 51,
            protects: "IOS-7391".into(),
            reason: "сетевой краш при инвалидации кеша".into(),
            broke_before: vec!["IOS-7325".into()],
            tests: vec![TestOut {
                id: "CardsTests/CardViewModelTests/test_reload_afterCacheInvalidation".into(),
                strength: TestStrength::Guarding,
                run: "xcodebuild test -only-testing:CardsTests".into(),
            }],
        }];
        full.skipped = Skipped {
            formatting: 4,
            moves: 2,
        };
        full.truncated = Some("events".into());
        full.warnings = vec!["revision_unreadable: …".into()];
        assert_eq!(
            validate(&schema, &to_value(Response::History(full))),
            Ok(())
        );
        // Every error code.
        for code in [
            ErrorCode::BadRange,
            ErrorCode::NotTracked,
            ErrorCode::NotARepo,
            ErrorCode::UnsupportedLanguage,
            ErrorCode::Internal,
        ] {
            let e = Response::Error(ErrorResponse::new(code, "…"));
            assert_eq!(validate(&schema, &to_value(e)), Ok(()));
        }
    }

    #[test]
    fn the_example_of_the_specification_matches_the_schema() {
        // docs/TZ.md, «Схема ответа why/1 (формат compact)», with the name
        // of the schema read as `swhy/1`.
        let example = json!({
          "schema": "swhy/1",
          "file": "Cards/CardViewModel.swift",
          "lines": [42, 58],
          "rev": "a1b2c3d",
          "symbols": ["swift:CardViewModel.reloadCards()"],
          "events": [
            {"date": "2025-09-18", "commit": "4f2e1aa", "type": "bugfix", "kind": "body_changed",
             "task": "IOS-7325", "title": "Fixes UI Bugs on feature 7325",
             "summary": "Список карт мигал при обновлении", "lines": [51], "caused": ["IOS-7391"]},
            {"date": "2025-10-02", "commit": "9c0d77e", "type": "bugfix", "kind": "body_changed",
             "task": "IOS-7391", "title": "Network crash on cache invalidation",
             "summary": "Запрос уходил с id из инвалидированного кеша", "lines": [51, 52]}
          ],
          "moves": [
            {"date": "2024-06-11", "kind": "cross_language", "from": "Legacy/CardsController.m", "confidence": "medium"},
            {"date": "2025-02-03", "kind": "moved_module", "from": "App", "to": "Cards"}
          ],
          "protected_lines": [
            {"line": 51, "protects": "IOS-7391", "reason": "сетевой краш при инвалидации кеша",
             "broke_before": ["IOS-7325"],
             "tests": [{"id": "CardsTests/CardViewModelTests/test_reload_afterCacheInvalidation",
                        "strength": "guarding", "run": "xcodebuild test ... -only-testing:..."}]}
          ],
          "skipped": {"formatting": 4, "moves": 2},
          "truncated": null,
          "warnings": []
        });
        assert_eq!(validate_response(&example), Ok(()));
        // And it reads back into the response types unchanged.
        let typed: Response = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(to_value(typed), example);
    }

    #[test]
    fn answers_outside_the_schema_are_rejected() {
        let good = to_value(Response::History(history()));
        let broken = |f: &dyn Fn(&mut Value)| {
            let mut v = good.clone();
            f(&mut v);
            v
        };
        let cases: Vec<(&str, Value)> = vec![
            (
                "unknown key in a move",
                broken(&|v| v["moves"][0]["commit"] = json!("f5caef6")),
            ),
            (
                "unknown top-level key",
                broken(&|v| v["generated_at"] = json!("2026-11-29")),
            ),
            (
                "missing required key",
                broken(&|v| {
                    v.as_object_mut().unwrap().remove("warnings");
                }),
            ),
            (
                "wrong schema name",
                broken(&|v| v["schema"] = json!("why/1")),
            ),
            (
                "unknown event kind",
                broken(&|v| v["events"][0]["kind"] = json!("edited")),
            ),
            (
                "unknown confidence",
                broken(&|v| v["events"][0]["confidence"] = json!("unsure")),
            ),
            (
                "three numbers in lines",
                broken(&|v| v["lines"] = json!([1, 2, 3])),
            ),
            (
                "negative line",
                broken(&|v| v["events"][0]["lines"] = json!([-1])),
            ),
            (
                "null for an optional key",
                broken(&|v| v["events"][0]["task"] = Value::Null),
            ),
            (
                "string for a number",
                broken(&|v| v["lines"] = json!(["1", "2"])),
            ),
            (
                "error with an extra key",
                json!({"schema": "swhy/1", "error": {"code": "internal", "message": "…"}, "events": []}),
            ),
            (
                "unknown error code",
                json!({"schema": "swhy/1", "error": {"code": "timeout", "message": "…"}}),
            ),
        ];
        for (what, value) in cases {
            assert!(validate_response(&value).is_err(), "{what}: {value}");
        }
    }

    #[test]
    fn a_schema_keyword_the_validator_does_not_know_is_an_error() {
        let schema = json!({"type": "string", "pattern": "^a"});
        assert!(validate(&schema, &json!("a")).is_err());
    }
}
