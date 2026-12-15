//! Emit tokens from a Swift syntax tree. Rules are local to their grammar
//! nodes so, for example, text in a string never undergoes a rewrite.
use std::{collections::HashMap, ops::Range};
use tree_sitter::{Node, Tree};

pub(crate) fn tree(src: &[u8]) -> Tree {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_swift::LANGUAGE.into())
        .expect("Swift ABI");
    parser.parse(src, None).expect("no cancellation callback")
}

pub(crate) fn children(n: Node<'_>) -> Vec<Node<'_>> {
    n.children(&mut n.walk())
        .filter(|c| !matches!(c.kind(), "comment" | "multiline_comment" | ";"))
        .collect()
}

pub(crate) fn text<'a>(n: Node<'_>, src: &'a [u8]) -> &'a str {
    n.utf8_text(src).unwrap_or_default()
}

pub fn swift(source: &str) -> String {
    let src = source.as_bytes();
    Form::new(src).render(tree(src).root_node())
}

pub(crate) struct Form<'a> {
    src: &'a [u8],
    pub replacements: HashMap<usize, String>,
}

impl<'a> Form<'a> {
    pub fn new(src: &'a [u8]) -> Self {
        Self {
            src,
            replacements: HashMap::new(),
        }
    }

    pub fn range(&self, root: Node<'_>, range: &Range<usize>) -> String {
        if let Some(node) = root.descendant_for_byte_range(range.start, range.end) {
            if node.byte_range() == *range {
                return self.render(node);
            }
            let parts = children(node)
                .into_iter()
                .filter(|n| range.contains(&n.start_byte()) && n.end_byte() <= range.end)
                .collect::<Vec<_>>();
            if !parts.is_empty() && parts[0].start_byte() == range.start {
                return self.join(&parts);
            }
        }
        super::normalize(
            crate::model::Lang::Swift,
            self.src,
            std::slice::from_ref(range),
        )
    }

    fn join(&self, nodes: &[Node<'_>]) -> String {
        nodes
            .iter()
            .map(|n| self.render(*n))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn render(&self, n: Node<'_>) -> String {
        if let Some(v) = self.replacements.get(&n.id()) {
            return v.clone();
        }
        let kind = n.kind();
        if matches!(kind, "comment" | "multiline_comment" | ";") {
            return String::new();
        }
        if n.child_count() == 0
            || matches!(
                kind,
                "line_string_literal"
                    | "multi_line_string_literal"
                    | "raw_string_literal"
                    | "regex_literal"
            )
        {
            return text(n, self.src).to_owned();
        }
        let mut kids = children(n);
        if kids.len() >= 2
            && kids[kids.len() - 2].kind() == ","
            && matches!(kids.last().unwrap().kind(), "]" | ")" | "}")
        {
            kids.remove(kids.len() - 2);
        }
        match kind {
            "source_file" => {
                // Never hoist imports out of a conditional compilation branch.
                let mut out = Vec::new();
                for run in kids.chunk_by(|a, b| {
                    a.kind() == "import_declaration" && b.kind() == "import_declaration"
                }) {
                    let mut entries = run.iter().map(|n| self.render(*n)).collect::<Vec<_>>();
                    if entries.len() > 1 {
                        entries.sort();
                    }
                    out.extend(entries);
                }
                return out.join(" ");
            }
            "class_body" | "protocol_body" | "enum_class_body"
                if !kids.iter().any(|c| c.kind() == "directive") =>
            {
                let internal = n.parent().is_some_and(|p| {
                    p.child_by_field_name("declaration_kind")
                        .is_some_and(|k| k.kind() != "extension")
                        && !children(p).iter().any(|k| {
                            k.kind() == "modifiers"
                                && text(*k, self.src)
                                    .split_whitespace()
                                    .any(|t| matches!(t, "public" | "open" | "package"))
                        })
                });
                let mut members = kids
                    .iter()
                    .filter(|c| c.is_named())
                    .map(|c| {
                        let s = self.render(*c);
                        // SwiftFormat removes redundant public inside internal types.
                        if internal && let Some(s) = s.strip_prefix("public ") {
                            return s.to_owned();
                        }
                        s
                    })
                    .collect::<Vec<_>>();
                members.sort();
                return if members.is_empty() {
                    "{ }".into()
                } else {
                    format!("{{ {} }}", members.join(" "))
                };
            }
            "attribute" if kids.first().is_some_and(|k| k.kind() == "@") => {
                return format!("@{}", self.join(&kids[1..]));
            }
            "navigation_expression" if kids.len() == 2 && kids[0].kind() == "self_expression" => {
                let suffix = children(kids[1]);
                if suffix.len() == 2 && suffix[0].kind() == "." {
                    return self.render(suffix[1]);
                }
            }
            "if_statement" | "guard_statement" | "while_statement" => {
                if let Some(condition) = n.child_by_field_name("condition")
                    && condition.kind() == "tuple_expression"
                {
                    let inner = children(condition);
                    if inner.len() == 3
                        && inner[0].kind() == "("
                        && inner[2].kind() == ")"
                        && let Some(i) = kids.iter().position(|k| *k == condition)
                    {
                        kids[i] = inner[1];
                    }
                }
                let mut i = 0;
                while i + 3 < kids.len() {
                    if kids[i].kind() == "value_binding_pattern"
                        && text(kids[i], self.src) == "let"
                        && kids[i + 2].kind() == "="
                        && text(kids[i + 1], self.src) == text(kids[i + 3], self.src)
                    {
                        kids.drain(i + 2..i + 4);
                    }
                    i += 1;
                }
            }
            "call_suffix"
                if kids.len() >= 2
                    && kids[0].kind() == "value_arguments"
                    && children(kids[0]).len() == 2 =>
            {
                kids.remove(0);
            }
            "value_arguments"
                if kids.len() >= 3
                    && kids[0].kind() == "("
                    && kids.last().unwrap().kind() == ")" =>
            {
                let last = kids[kids.len() - 2];
                if let Some(lambda) = last
                    .child_by_field_name("value")
                    .filter(|v| v.kind() == "lambda_literal")
                {
                    if kids.len() == 3 {
                        return self.render(lambda);
                    }
                    if kids[kids.len() - 3].kind() == "," {
                        return format!(
                            "{} ) {}",
                            self.join(&kids[..kids.len() - 3]),
                            self.render(lambda)
                        );
                    }
                }
            }
            "statements"
                if kids.len() == 1
                    && kids[0].kind() == "control_transfer_statement"
                    && n.parent().is_some_and(|p| {
                        matches!(
                            p.kind(),
                            "function_body"
                                | "lambda_literal"
                                | "computed_property"
                                | "computed_getter"
                        )
                    }) =>
            {
                let transfer = children(kids[0]);
                if transfer.first().is_some_and(|t| t.kind() == "return") && transfer.len() == 2 {
                    return self.render(transfer[1]);
                }
            }
            "parameter" if n.child_by_field_name("external_name").is_some() => {
                // SwiftFormat turns an unused internal parameter into "_".
                if let Some(name) = n.child_by_field_name("name")
                    && !self.replacements.contains_key(&name.id())
                    && let Some(body) = n.parent().and_then(|p| p.child_by_field_name("body"))
                    && !text(body, self.src).contains(text(name, self.src))
                {
                    return kids
                        .iter()
                        .map(|k| {
                            if *k == name {
                                "_".into()
                            } else {
                                self.render(*k)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                }
            }
            _ => {}
        }
        self.join(&kids)
    }
}
