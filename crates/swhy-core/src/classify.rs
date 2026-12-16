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

/// Compare two Swift declarations or snippets. No type resolution is assumed.
pub fn classify_swift(before: &str, after: &str) -> Classification {
    let (a, b) = (before.as_bytes(), after.as_bytes());
    let concurrency = added_concurrency(a, b);
    let ta = tree(a);
    let tb = tree(b);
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

fn declare_pattern<'a>(
    src: &'a [u8],
    pattern: Node<'_>,
    names: &mut Vec<&'a str>,
    form: &mut Form<'_>,
) {
    match pattern.kind() {
        "simple_identifier" if text(pattern, src) != "_" => declare(src, pattern, names, form),
        "pattern" => {
            for child in children(pattern) {
                declare_pattern(src, child, names, form);
            }
        }
        _ => {}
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
            declare_pattern(src, item, names, form);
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
    if matches!(kind, "if_statement" | "while_statement" | "guard_statement") {
        let mut pending = None;
        let kids = children(n);
        let mut success = Vec::new();
        for (i, &child) in kids.iter().enumerate() {
            // The initializer sees the old scope. A subsequent condition
            // or the success block can use the new binding.
            if matches!(child.kind(), "," | "{" | "else")
                && let Some(name) = pending.take()
            {
                declare(src, name, names, form);
            }
            if child.kind() == "else" {
                if kind == "guard_statement" {
                    success = names[outer..].to_vec();
                }
                names.truncate(outer);
            }
            if child.kind() == "simple_identifier"
                && i > 0
                && kids[i - 1].kind() == "value_binding_pattern"
                && kids.get(i + 1).is_some_and(|k| k.kind() == "=")
            {
                pending = Some(child);
            } else {
                bind(src, child, names, form);
            }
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
                declare_pattern(src, pattern, names, form);
            }
            if child.kind() == "pattern" {
                pending = Some(child);
            } else {
                bind(src, child, names, form);
            }
        }
        if let Some(pattern) = pending {
            declare_pattern(src, pattern, names, form);
        }
        return;
    }
    let top = parent == Some("source_file") && children(n.parent().unwrap()).len() == 1;
    let declaration = match kind {
        "function_declaration" | "class_declaration" if top => n.child_by_field_name("name"),
        "parameter" | "lambda_parameter" => n.child_by_field_name("name"),
        _ => None,
    };
    if kind == "function_declaration"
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
