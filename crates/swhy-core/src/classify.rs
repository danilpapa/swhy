//! Swift change classes, independent of commit messages.
use crate::{
    model::{ChangeClass::*, Classification, Lang},
    parse::canon::{self, Form, children, text, tree},
};
use tree_sitter::Node;

fn added_concurrency(a: &[u8], b: &[u8]) -> bool {
    let count = |src: &[u8]| {
        let mut totals = [0; 5];
        for t in canon::tokens(Lang::Swift, src, 0..src.len()) {
            if let Some(i) = [
                "@MainActor",
                "Sendable",
                "@Sendable",
                "nonisolated",
                "async",
            ]
            .iter()
            .position(|v| *v == t.text(src))
            {
                totals[i] += 1;
            }
        }
        totals
    };
    count(b).iter().zip(count(a)).any(|(x, y)| *x > y)
}

// tree-sitter-swift can report a stray ERROR for "} ;" after a local
// declaration. Retry only with horizontal trivia removed at this token
// boundary. The original source is retained if any syntax error remains.
fn declaration_tree(src: &[u8]) -> (std::borrow::Cow<'_, [u8]>, tree_sitter::Tree) {
    let original = tree(src);
    if original.root_node().has_error() && src.contains(&b';') {
        let tokens = canon::tokens(Lang::Swift, src, 0..src.len());
        let mut compact = Vec::new();
        let mut start = 0;
        for pair in tokens.windows(2) {
            let gap = pair[0].range.end..pair[1].range.start;
            if pair[0].text(src) == "}"
                && pair[1].text(src) == ";"
                && !gap.is_empty()
                && src[gap.clone()].iter().all(|b| matches!(b, b' ' | b'\t'))
            {
                compact.extend_from_slice(&src[start..gap.start]);
                start = gap.end;
            }
        }
        if start > 0 {
            compact.extend_from_slice(&src[start..]);
            let parsed = tree(&compact);
            if !parsed.root_node().has_error() {
                return (compact.into(), parsed);
            }
        }
    }
    (src.into(), original)
}

/// Compare two Swift declarations or snippets. No type resolution is assumed.
pub fn classify_swift(before: &str, after: &str) -> Classification {
    let (a, ta) = declaration_tree(before.as_bytes());
    let (b, tb) = declaration_tree(after.as_bytes());
    let (a, b) = (a.as_ref(), b.as_ref());
    let concurrency = added_concurrency(a, b);
    let (old, new) = (ta.root_node(), tb.root_node());
    let (left, right) = (Form::new(a).render(old), Form::new(b).render(new));
    let class = if concurrency {
        Semantic
    } else if left == right {
        if canon::swift_tokens(old, a) == canon::swift_tokens(new, b) {
            FormatOnly
        } else {
            Refactoring
        }
    } else if old.has_error() || new.has_error() {
        Semantic
    } else if alpha(a, old) == alpha(b, new) {
        RenameOnly
    } else if structural(a, old, &right) || structural(b, new, &left) {
        Refactoring
    } else {
        Semantic
    };
    Classification { class, concurrency }
}

fn alpha(src: &[u8], root: Node<'_>) -> String {
    let mut form = Form::new(src);
    let mut names = Vec::new();
    bind(src, root, &mut names, &mut form);
    form.render(root)
}

fn declare<'a>(src: &'a [u8], name: Node<'_>, names: &mut Vec<&'a str>, form: &mut Form<'_>) {
    names.push(text(name, src));
    form.replacements
        .insert(name.id(), format!("${}", names.len()));
}

// A leading let/var applies to the whole pattern, while a nested
// let/var only introduces names in its own payload. Enum cases and
// associated-value labels are references, never new local names.
fn declare_pattern<'a>(
    src: &'a [u8],
    parts: &[Node<'_>],
    mut binding: bool,
    names: &mut Vec<&'a str>,
    form: &mut Form<'_>,
) {
    for (i, &part) in parts.iter().enumerate() {
        match part.kind() {
            "value_binding_pattern" => binding = true,
            "pattern" | "switch_pattern" => {
                declare_pattern(src, &children(part), binding, names, form)
            }
            "simple_identifier"
                if binding
                    && text(part, src) != "_"
                    && !(i > 0 && parts[i - 1].kind() == ".")
                    && !parts.get(i + 1).is_some_and(|p| {
                        p.kind() == ":" && i > 0 && matches!(parts[i - 1].kind(), "(" | ",")
                    }) =>
            {
                declare(src, part, names, form)
            }
            _ => {}
        }
    }
}

// A binding becomes visible after its initializer. The scope stack is
// truncated on exit, preserving references to a shadowed outer binding.
fn bind<'a>(src: &'a [u8], n: Node<'_>, names: &mut Vec<&'a str>, form: &mut Form<'_>) {
    let kind = n.kind();
    let outer = names.len();
    let parent = n.parent().map(|p| p.kind());
    let scope = matches!(
        kind,
        "source_file"
            | "statements"
            | "function_declaration"
            | "lambda_literal"
            | "init_declaration"
            | "subscript_declaration"
    );
    if kind == "simple_identifier"
        && !matches!(
            parent,
            Some(
                "navigation_suffix"
                    | "value_argument_label"
                    | "pattern"
                    | "parameter"
                    | "lambda_parameter"
            )
        )
    {
        if let Some(i) = names.iter().rposition(|v| *v == text(n, src)) {
            form.replacements.insert(n.id(), format!("${}", i + 1));
        }
        return;
    }
    if kind == "for_statement" {
        if let Some(collection) = n.child_by_field_name("collection") {
            bind(src, collection, names, form);
        }
        if let Some(item) = n.child_by_field_name("item") {
            declare_pattern(src, &[item], true, names, form);
        }
        for child in children(n)
            .into_iter()
            .filter(|c| matches!(c.kind(), "where_clause" | "statements"))
        {
            bind(src, child, names, form);
        }
        names.truncate(outer);
        return;
    }
    if matches!(kind, "switch_entry" | "catch_block") {
        for child in children(n) {
            if matches!(child.kind(), "switch_pattern" | "pattern") {
                declare_pattern(src, &[child], false, names, form);
            } else {
                bind(src, child, names, form);
            }
        }
        names.truncate(outer);
        return;
    }
    if matches!(kind, "if_statement" | "while_statement" | "guard_statement") {
        let kids = children(n);
        let mut success = Vec::new();
        // Swift's grammar flattens the outer pattern into condition
        // siblings. A comma in a tuple is not a condition separator.
        let mut i = 0;
        while i < kids.len() {
            let child = kids[i];
            if matches!(child.kind(), "case" | "value_binding_pattern") {
                let start = i;
                let mut depth = 0;
                while i < kids.len() {
                    match kids[i].kind() {
                        "(" => depth += 1,
                        ")" => depth -= 1,
                        "=" | "," | "{" | "else" if depth == 0 => break,
                        _ => {}
                    }
                    i += 1;
                }
                let pattern = &kids[start..i];
                if kids.get(i).is_some_and(|k| k.kind() == "=") {
                    i += 1;
                    while i < kids.len() && !matches!(kids[i].kind(), "," | "{" | "else") {
                        bind(src, kids[i], names, form);
                        i += 1;
                    }
                    declare_pattern(src, pattern, false, names, form);
                } else {
                    // A shorthand binding uses the incoming name too.
                    for &part in pattern {
                        bind(src, part, names, form);
                    }
                }
                continue;
            }
            if child.kind() == "else" {
                if kind == "guard_statement" {
                    success = names[outer..].to_vec();
                }
                names.truncate(outer);
            }
            bind(src, child, names, form);
            i += 1;
        }
        names.truncate(outer);
        names.extend(success);
        return;
    }
    if kind == "property_declaration" && matches!(parent, Some("statements" | "source_file")) {
        // A tuple is bound as a unit. Comma-separated declarations see
        // earlier initializers but cannot refer to their own new names.
        let mut pending = None;
        for child in children(n) {
            if child.kind() == ","
                && let Some(pattern) = pending.take()
            {
                declare_pattern(src, &[pattern], true, names, form);
            }
            if child.kind() == "pattern" {
                pending = Some(child);
            } else {
                bind(src, child, names, form);
            }
        }
        if let Some(pattern) = pending {
            declare_pattern(src, &[pattern], true, names, form);
        }
        return;
    }
    let top = parent == Some("source_file") && children(n.parent().unwrap()).len() == 1;
    // Local functions are in scope throughout the block, even for
    // calls before their definition and mutually recursive calls.
    if kind == "statements" {
        for child in children(n) {
            if child.kind() == "function_declaration"
                && let Some(name) = child.child_by_field_name("name")
            {
                declare(src, name, names, form);
            }
        }
    }
    let local_function = kind == "function_declaration" && parent == Some("statements");
    let declaration = match kind {
        "function_declaration" | "class_declaration" if top || local_function => {
            n.child_by_field_name("name")
        }
        "capture_list_item" if n.child_by_field_name("value").is_some() => {
            n.child_by_field_name("name")
        }
        "parameter" | "lambda_parameter" => n.child_by_field_name("name"),
        _ => None,
    };
    if kind == "function_declaration"
        && !local_function
        && let Some(name) = declaration
    {
        declare(src, name, names, form);
    }
    for child in children(n) {
        if Some(child) != declaration {
            bind(src, child, names, form);
        }
    }
    if kind != "function_declaration"
        && let Some(name) = declaration
    {
        declare(src, name, names, form);
    }
    if scope {
        names.truncate(outer);
    }
}

fn structural(src: &[u8], root: Node<'_>, target: &str) -> bool {
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        let kids = children(node);
        pending.extend(kids.iter().copied());
        if !matches!(node.kind(), "statements" | "source_file") {
            continue;
        }
        for (i, k) in kids.iter().enumerate() {
            let tail = &kids[i + 1..];
            if tail.is_empty() {
                continue;
            }
            let mut form = Form::new(src);
            match k.kind() {
                "guard_statement" => {
                    let parts = children(*k);
                    let Some(pos) = parts.iter().position(|n| n.kind() == "else") else {
                        continue;
                    };
                    if pos < 3 || text(parts[1], src) != "let" {
                        continue;
                    }
                    let cond = form.render(*k);
                    let Some((cond, fail)) = cond
                        .strip_prefix("guard ")
                        .and_then(|s| s.split_once(" else "))
                    else {
                        continue;
                    };
                    let body = tail
                        .iter()
                        .map(|n| form.render(*n))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let success = format!("if {cond} {{ {body} }}");
                    for n in tail {
                        form.replacements.insert(n.id(), String::new());
                    }
                    form.replacements
                        .insert(k.id(), format!("{success} else {fail}"));
                    if form.render(root) == target {
                        return true;
                    }
                    if fail != "{ return }" {
                        continue;
                    }
                    form.replacements.insert(k.id(), success);
                }
                "property_declaration" => {
                    let parts = children(*k);
                    if parts.len() != 4 || text(parts[0], src) != "let" || parts[2].kind() != "=" {
                        continue;
                    }
                    let Some(name) = parts[1].child_by_field_name("bound_identifier") else {
                        continue;
                    };
                    let mut search = tail.to_vec();
                    let mut uses = Vec::new();
                    while let Some(n) = search.pop() {
                        if n.kind() == "simple_identifier" && text(n, src) == text(name, src) {
                            uses.push(n)
                        }
                        search.extend(children(n));
                    }
                    if uses.len() != 1
                        || uses[0].parent().is_some_and(|p| {
                            matches!(
                                p.kind(),
                                "navigation_suffix" | "value_argument_label" | "pattern"
                            )
                        })
                    {
                        continue;
                    }
                    form.replacements.insert(k.id(), String::new());
                    form.replacements
                        .insert(uses[0].id(), form.render(parts[3]));
                }
                _ => continue,
            }
            if form.render(root) == target {
                return true;
            }
        }
    }
    false
}

/// Matching and location are supplied by E4/E5. An extension migration
/// alone is a refactoring, but an accompanying semantic edit takes priority.
pub fn symbols(
    old: &crate::parse::ParsedSymbol,
    new: &crate::parse::ParsedSymbol,
) -> Classification {
    let mut result = if old.snapshot.lang == Lang::Swift {
        classify_swift(&old.declaration, &new.declaration)
    } else {
        let same = old.snapshot.signature_hash == new.snapshot.signature_hash
            && old.snapshot.body_hash == new.snapshot.body_hash;
        Classification {
            class: if same { FormatOnly } else { Semantic },
            concurrency: false,
        }
    };
    if old.in_extension != new.in_extension && new.snapshot.lang == Lang::Swift {
        result.class = result.class.max(Refactoring);
    }
    result
}

use crate::{
    git::repo::Repo,
    model::{CommitClassification, CommitType, Confidence, Task},
};
use gix::{ObjectId, object::tree::diff::ChangeDetached};
use regex::Regex;
use std::sync::LazyLock;

pub const CLASSIFIER_VERSION: i64 = 2;

/// E8 baseline, shared with the last rule in the classifier.
pub fn bug_keywords(message: &str) -> bool {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(fix(es|ed|ing)?|bugs?|crash(es|ed|ing)?|regressions?|hotfix(es)?|EXC_BAD_ACCESS|leaks?|retain cycle|force unwrap|main thread|deadlock|race|nil|краш\w*|баг\w*|исправ\w*|падени\w*)\b").unwrap()
    });
    PATTERN.is_match(message)
}

fn files(paths: &[String]) -> Option<CommitType> {
    if paths.is_empty() {
        return None;
    }
    if paths.iter().all(|p| {
        p.split('/').any(|s| {
            s == "Test"
                || s.ends_with("Tests")
                || s.rsplit_once('.')
                    .is_some_and(|(stem, _)| stem.ends_with("Tests") || stem.ends_with("Test"))
        })
    }) {
        return Some(CommitType::Test);
    }
    paths
        .iter()
        .all(|p| {
            let file = p.rsplit('/').next().unwrap();
            matches!(file, "Package.swift" | "Project.swift" | "Podfile")
                || file.ends_with(".pbxproj")
                || file.ends_with(".xcconfig")
        })
        .then_some(CommitType::Build)
}

fn structure(repo: &Repo, changes: &[ChangeDetached]) -> Option<CommitType> {
    if changes.is_empty() {
        return None;
    }
    let mut ty = CommitType::Formatting;
    for change in changes {
        let ChangeDetached::Modification {
            location,
            previous_id,
            id,
            previous_entry_mode,
            entry_mode,
        } = change
        else {
            return None;
        };
        if !entry_mode.is_blob() || entry_mode != previous_entry_mode {
            return None;
        }
        let lang = crate::parse::lang_for_path(&location.to_string())?;
        let a = repo.blob(*previous_id).ok()?;
        let b = repo.blob(*id).ok()?;
        if lang == Lang::Swift {
            match classify_swift(std::str::from_utf8(&a).ok()?, std::str::from_utf8(&b).ok()?).class
            {
                FormatOnly => (),
                RenameOnly | Refactoring => ty = CommitType::Refactoring,
                Semantic => return None,
            }
        } else if !crate::git::ignore::formatting(lang, &a, &b) {
            return None;
        }
    }
    Some(ty)
}

pub(crate) fn strong_signal(
    repo: &Repo,
    id: ObjectId,
    parents: &[ObjectId],
) -> Result<Option<CommitType>, Box<dyn std::error::Error>> {
    let git = repo.gix();
    let before = match parents.first() {
        Some(p) => git.find_commit(*p)?.tree()?,
        None => git.empty_tree(),
    };
    let after = git.find_commit(id)?.tree()?;
    let mut changes = git.diff_tree_to_tree(
        &before,
        &after,
        gix::diff::Options::default().with_rewrites(None),
    )?;
    // A changed directory is also reported by gix, alongside its changed files.
    changes.retain(|c| !c.entry_mode().is_tree());
    let paths = changes
        .iter()
        .map(|c| c.location().to_string())
        .collect::<Vec<_>>();
    Ok(structure(repo, &changes).or_else(|| files(&paths)))
}

pub(crate) fn decide(
    message: &str,
    merge: bool,
    strong: Option<CommitType>,
    branches: &[String],
    tasks: Vec<Task>,
) -> CommitClassification {
    use CommitType::*;
    use Confidence::*;
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(fix|hotfix|feat|refactor|test|build|chore)(?:\([^)]+\))?!?:").unwrap()
    });
    static BRANCH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(bugfix|hotfix|fix)/").unwrap());
    let mut warnings = Vec::new();
    let bug = tasks.iter().find(|t| {
        matches!(
            t.kind.to_lowercase().as_str(),
            "bug" | "defect" | "incident" | "regression"
        )
    });
    let (commit_type, confidence) = if let Some(t @ (Formatting | Refactoring)) = strong {
        if let Some(task) = bug {
            warnings.push(format!(
                "tracker_conflict: {} {} overridden by {t:?}",
                task.key.as_str(),
                task.kind
            ));
        }
        (t, High)
    } else if bug.is_some() {
        (Bugfix, High)
    } else if let Some(t) = strong {
        (t, High)
    } else if let Some(c) = PREFIX.captures(message) {
        (
            match c[1].to_lowercase().as_str() {
                "fix" | "hotfix" => Bugfix,
                "feat" => Feature,
                "refactor" => Refactoring,
                "test" => Test,
                _ => Build,
            },
            Medium,
        )
    } else if (merge || message.starts_with("Merge ")) && BRANCH.is_match(message)
        || branches.iter().any(|b| BRANCH.is_match(b))
    {
        (Bugfix, Medium)
    } else if bug_keywords(message) {
        (Bugfix, Low)
    } else if merge {
        (Merge, High)
    } else {
        (Unknown, Low)
    };
    CommitClassification {
        commit_type,
        confidence,
        tasks,
        warnings,
    }
}

#[cfg(test)]
mod commit_rules {
    use super::*;
    use CommitType::*;
    use Confidence::*;

    #[test]
    fn conventional_branch_and_keyword_precedence() {
        for (msg, merge, branches, expected) in [
            ("fix(ui): crash", false, vec![], (Bugfix, Medium)),
            ("hotfix: crash", false, vec![], (Bugfix, Medium)),
            ("feat: fix", false, vec![], (Feature, Medium)),
            (
                "refactor(scope)!: code",
                false,
                vec![],
                (CommitType::Refactoring, Medium),
            ),
            ("test: regression", false, vec![], (Test, Medium)),
            ("build: crash", false, vec![], (Build, Medium)),
            ("chore: clean", false, vec![], (Build, Medium)),
            (
                "Merge branch 'bugfix/j' into main",
                true,
                vec![],
                (Bugfix, Medium),
            ),
            ("Merge remote", true, vec![], (Merge, High)),
            (
                "update",
                false,
                vec!["hotfix/ios".to_owned()],
                (Bugfix, Medium),
            ),
            ("Исправление падения", false, vec![], (Bugfix, Low)),
            ("prefix fixture trace buggy", false, vec![], (Unknown, Low)),
        ] {
            let v = decide(msg, merge, None, &branches, vec![]);
            assert_eq!((v.commit_type, v.confidence), expected, "{msg}");
        }
        for word in [
            "fix",
            "bug",
            "crash",
            "regression",
            "hotfix",
            "EXC_BAD_ACCESS",
            "leak",
            "retain cycle",
            "force unwrap",
            "main thread",
            "deadlock",
            "race",
            "nil",
            "краш",
            "баг",
            "исправ",
            "падени",
        ] {
            assert!(bug_keywords(word), "{word}");
        }
    }

    #[test]
    fn build_paths_are_exclusive() {
        let mut paths = [
            "Package.swift",
            "Project.swift",
            "X/App.xcodeproj/project.pbxproj",
            "Podfile",
            "config.xcconfig",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(files(&paths), Some(Build));
        paths.push("App.swift".into());
        assert_eq!(files(&paths), None);
    }
}
