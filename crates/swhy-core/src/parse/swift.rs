//! tree-sitter-swift front-end: declarations and statements of a Swift file.
//!
//! Follows «Подводные камни API» of docs/TZ.md: `class_declaration` is a
//! class, struct, enum, extension or actor by its `declaration_kind` field;
//! the name of an extension is a `user_type`; the name is taken only with
//! `child_by_field_name("name")` (the field is also put on result and
//! parameter types); a subscript has no name; parameters are direct children
//! with an optional `external_name`; `#if` directives are flat sibling
//! `directive` nodes.

use std::ops::Range;

use tree_sitter::Node;

use super::{RawParam, RawStatement, RawSymbol};
use crate::model::{PathStep, SymbolKind};

/// Context of a declaration list (a file, a type body).
#[derive(Clone, Default)]
struct Ctx {
    container: Vec<String>,
    in_extension: bool,
    in_protocol: bool,
    conditional: Vec<String>,
    statements: bool,
}

fn text<'a>(node: Node<'_>, src: &'a [u8]) -> &'a str {
    node.utf8_text(src).unwrap_or("")
}

/// Directive text with whitespace runs collapsed: `#if  os(iOS)` → `#if os(iOS)`.
pub(crate) fn directive_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Tracks `#if` / `#elseif` / `#else` / `#endif` over sibling nodes.
#[derive(Default)]
pub(crate) struct Directives {
    /// (text of the opening `#if`, text of the current branch).
    stack: Vec<(String, String)>,
}

impl Directives {
    pub(crate) fn apply(&mut self, directive: &str) {
        let d = directive_text(directive);
        let word = d.split_whitespace().next().unwrap_or("");
        match word {
            "#if" | "#ifdef" | "#ifndef" => self.stack.push((d.clone(), d)),
            "#elseif" | "#elif" | "#else" => {
                if let Some((open, current)) = self.stack.last_mut() {
                    *current = format!("{open} / {d}");
                }
            }
            "#endif" => {
                self.stack.pop();
            }
            _ => {}
        }
    }

    pub(crate) fn current(&self) -> impl Iterator<Item = String> + '_ {
        self.stack.iter().map(|(_, current)| current.clone())
    }
}

/// Parses `src` and returns its declarations and whether tree-sitter found
/// an error anywhere in the file.
pub fn parse(
    parser: &mut tree_sitter::Parser,
    src: &[u8],
    statements: bool,
) -> (Vec<RawSymbol>, bool, Option<tree_sitter::Tree>) {
    let Some(tree) = parser.parse(src, None) else {
        return (Vec::new(), true, None);
    };
    let root = tree.root_node();
    let mut out = Vec::new();
    members(
        root,
        src,
        &Ctx {
            statements,
            ..Ctx::default()
        },
        &mut out,
    );
    (out, root.has_error(), Some(tree))
}

fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut c = node.walk();
    node.named_children(&mut c).collect()
}

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut c = node.walk();
    node.children(&mut c).collect()
}

fn child_of_kind<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    named_children(node).into_iter().find(|c| c.kind() == kind)
}

/// Walks a declaration list.
fn members(list: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    let mut directives = Directives::default();
    // An `ERROR` sibling right before a declaration (only directives and
    // comments between) is a broken part of it, for example an attribute
    // wrapped in `#if`: the declaration is marked degraded too
    // (docs/decisions.md ADR-16).
    let mut pending_error = false;
    for node in named_children(list) {
        match node.kind() {
            "directive" => {
                directives.apply(text(node, src));
                continue;
            }
            "comment" | "multiline_comment" => continue,
            "ERROR" => {
                pending_error = true;
                continue;
            }
            _ => {}
        }
        let mut conditional = ctx.conditional.clone();
        conditional.extend(directives.current());
        let ctx = Ctx {
            conditional,
            ..ctx.clone()
        };
        let first = out.len();
        declaration(node, src, &ctx, out);
        if std::mem::take(&mut pending_error)
            && let Some(symbol) = out.get_mut(first)
        {
            symbol.degraded = true;
        }
    }
}

/// Labels of the parameters: `external_name` or, without it, the internal
/// name (docs/TZ.md, «tree-sitter-swift: параметры»).
fn params(decl: Node<'_>, src: &[u8]) -> Vec<RawParam> {
    named_children(decl)
        .into_iter()
        .filter(|x| x.kind() == "parameter")
        .map(|p| {
            let mut c = p.walk();
            let names: Vec<Node<'_>> = p.children_by_field_name("name", &mut c).collect();
            let name = names.first().map(|n| text(*n, src)).unwrap_or("");
            let label = p
                .child_by_field_name("external_name")
                .map(|e| text(e, src))
                .unwrap_or(name);
            let type_text = if names.len() > 1 {
                names.last().map(|n| text(*n, src)).unwrap_or("")
            } else {
                ""
            };
            RawParam {
                label: label.to_string(),
                name: name.to_string(),
                type_text: type_text.to_string(),
            }
        })
        .collect()
}

fn labels(params: &[RawParam]) -> String {
    params.iter().map(|p| format!("{}:", p.label)).collect()
}

/// Container path of an extension: `extension A.B<T>` → `["A", "B"]`.
fn extended_type(name: Node<'_>, src: &[u8]) -> Vec<String> {
    let parts: Vec<String> = named_children(name)
        .into_iter()
        .filter(|c| c.kind() == "type_identifier")
        .map(|c| text(c, src).to_string())
        .collect();
    if parts.is_empty() {
        // Not a plain user type (for example a tuple); keep the text
        // without generic arguments.
        let t = text(name, src);
        vec![t.split('<').next().unwrap_or(t).trim().to_string()]
    } else {
        parts
    }
}

#[allow(clippy::too_many_arguments)]
fn symbol(
    node: Node<'_>,
    ctx: &Ctx,
    name: String,
    kind: SymbolKind,
    signature: Vec<Range<usize>>,
    body: Option<Range<usize>>,
    params: Vec<RawParam>,
    statements: Vec<RawStatement>,
) -> RawSymbol {
    // A protocol requirement is a declaration without a body, a symbol of
    // kind `Type` (docs/TZ.md, E2, step 1; docs/decisions.md ADR-16).
    let (kind, signature, body, statements) = if ctx.in_protocol {
        (SymbolKind::Type, vec![node.byte_range()], None, Vec::new())
    } else {
        (kind, signature, body, statements)
    };
    RawSymbol {
        container: ctx.container.clone(),
        name,
        kind,
        range: node.byte_range(),
        signature,
        body,
        params,
        decl_only: ctx.in_protocol,
        in_extension: ctx.in_extension,
        conditional: ctx.conditional.clone(),
        degraded: node.has_error(),
        statements,
    }
}

/// Signature of a declaration with a body: everything before the body.
fn before(node: Node<'_>, body: Option<Node<'_>>) -> Vec<Range<usize>> {
    match body {
        Some(b) => vec![node.start_byte()..b.start_byte()],
        None => vec![node.byte_range()],
    }
}

fn declaration(node: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    match node.kind() {
        "class_declaration" | "protocol_declaration" => {
            let kind = node
                .child_by_field_name("declaration_kind")
                .map(|k| k.kind())
                .unwrap_or("");
            let Some(name) = node.child_by_field_name("name") else {
                return;
            };
            let body = node.child_by_field_name("body");
            let inner = if kind == "extension" {
                Ctx {
                    container: extended_type(name, src),
                    in_extension: true,
                    in_protocol: false,
                    conditional: ctx.conditional.clone(),
                    statements: ctx.statements,
                }
            } else {
                let type_name = text(name, src).to_string();
                // A type nested in a protocol is not valid Swift; it is still
                // a type.
                let type_ctx = Ctx {
                    in_protocol: false,
                    ..ctx.clone()
                };
                out.push(symbol(
                    node,
                    &type_ctx,
                    type_name.clone(),
                    SymbolKind::Type,
                    before(node, body),
                    body.map(|b| b.byte_range()),
                    Vec::new(),
                    Vec::new(),
                ));
                let mut container = ctx.container.clone();
                container.push(type_name);
                Ctx {
                    container,
                    in_extension: false,
                    in_protocol: node.kind() == "protocol_declaration",
                    conditional: ctx.conditional.clone(),
                    statements: ctx.statements,
                }
            };
            if let Some(body) = body {
                members(body, src, &inner, out);
            }
        }
        "function_declaration" | "protocol_function_declaration" => {
            let Some(name) = node.child_by_field_name("name") else {
                return;
            };
            let ps = params(node, src);
            let body = node.child_by_field_name("body");
            let kind = if ctx.container.is_empty() {
                SymbolKind::Function
            } else {
                SymbolKind::Method
            };
            let statements = body
                .filter(|_| ctx.statements)
                .map(|b| body_statements(b, src))
                .unwrap_or_default();
            out.push(symbol(
                node,
                ctx,
                format!("{}({})", text(name, src), labels(&ps)),
                kind,
                before(node, body),
                body.map(|b| b.byte_range()),
                ps,
                statements,
            ));
        }
        "init_declaration" => {
            let ps = params(node, src);
            let body = node.child_by_field_name("body");
            let statements = body
                .filter(|_| ctx.statements)
                .map(|b| body_statements(b, src))
                .unwrap_or_default();
            out.push(symbol(
                node,
                ctx,
                format!("init({})", labels(&ps)),
                SymbolKind::Init,
                before(node, body),
                body.map(|b| b.byte_range()),
                ps,
                statements,
            ));
        }
        "deinit_declaration" => {
            let body = node.child_by_field_name("body");
            let statements = body
                .filter(|_| ctx.statements)
                .map(|b| body_statements(b, src))
                .unwrap_or_default();
            out.push(symbol(
                node,
                ctx,
                "deinit".to_string(),
                SymbolKind::Deinit,
                before(node, body),
                body.map(|b| b.byte_range()),
                Vec::new(),
                statements,
            ));
        }
        "subscript_declaration" => {
            let ps = params(node, src);
            let body = child_of_kind(node, "computed_property");
            let statements = body
                .map(|b| accessor_statements(b, src))
                .unwrap_or_default();
            out.push(symbol(
                node,
                ctx,
                format!("subscript({})", labels(&ps)),
                SymbolKind::Subscript,
                before(node, body),
                body.map(|b| b.byte_range()),
                ps,
                statements,
            ));
        }
        "property_declaration" | "protocol_property_declaration" => {
            properties(node, src, ctx, out);
        }
        "associatedtype_declaration" => {
            if let Some(name) = node.child_by_field_name("name") {
                out.push(symbol(
                    node,
                    ctx,
                    text(name, src).to_string(),
                    SymbolKind::Type,
                    vec![node.byte_range()],
                    None,
                    Vec::new(),
                    Vec::new(),
                ));
            }
        }
        _ => {}
    }
}

/// One symbol per binding with a plain name: `var a = 1, b = 2` gives `a`
/// and `b`. The signature is the part before the first binding plus the
/// binding's name and type; the body is its initial value, accessors and
/// observers.
fn properties(node: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    let kids = children(node);
    let is_name = |i: usize| node.field_name_for_child(i as u32) == Some("name");
    let name_positions: Vec<usize> = (0..kids.len()).filter(|&i| is_name(i)).collect();
    let Some(&first) = name_positions.first() else {
        return;
    };
    let head = node.start_byte()..kids[first].start_byte();
    for (n, &pos) in name_positions.iter().enumerate() {
        let pattern = kids[pos];
        let Some(ident) = pattern.child_by_field_name("bound_identifier") else {
            continue;
        };
        let end = name_positions.get(n + 1).copied().unwrap_or(kids.len());
        let segment = &kids[pos + 1..end];
        let mut sig_end = pattern.end_byte();
        let mut body: Option<Range<usize>> = None;
        let mut statements = Vec::new();
        for part in segment {
            match part.kind() {
                "type_annotation" => sig_end = part.end_byte(),
                "computed_property" | "willset_didset_block" => {
                    statements = accessor_statements(*part, src);
                    body = Some(body.map_or(part.start_byte(), |b| b.start)..part.end_byte());
                }
                "," | "=" => {}
                _ if part.is_named() && body.is_none() && part.kind() != "comment" => {
                    body = Some(part.byte_range());
                }
                _ if part.is_named() && part.kind() != "comment" => {
                    if let Some(b) = &mut body {
                        b.end = part.end_byte();
                    }
                }
                _ => {}
            }
        }
        let decl_only = ctx.in_protocol || node.kind() == "protocol_property_declaration";
        let signature = if decl_only {
            vec![node.byte_range()]
        } else {
            vec![head.clone(), pattern.start_byte()..sig_end]
        };
        let mut sym = symbol(
            node,
            ctx,
            text(ident, src).to_string(),
            SymbolKind::Property,
            signature,
            if decl_only { None } else { body },
            Vec::new(),
            statements,
        );
        sym.decl_only = decl_only;
        out.push(sym);
    }
}

/// Statements of a `function_body`.
fn body_statements(body: Node<'_>, src: &[u8]) -> Vec<RawStatement> {
    let mut out = Vec::new();
    if let Some(list) = child_of_kind(body, "statements") {
        block(&statement_nodes(list), src, &[PathStep::Body], &mut out);
    }
    out
}

/// Statements of a `computed_property` or `willset_didset_block`: a
/// shorthand getter is the body itself, accessors are `Accessor(n)`.
fn accessor_statements(node: Node<'_>, src: &[u8]) -> Vec<RawStatement> {
    let mut out = Vec::new();
    if let Some(list) = child_of_kind(node, "statements") {
        block(&statement_nodes(list), src, &[PathStep::Body], &mut out);
        return out;
    }
    let accessors = named_children(node)
        .into_iter()
        .filter(|c| !matches!(c.kind(), "comment" | "multiline_comment" | "directive"));
    for (i, accessor) in accessors.enumerate() {
        if let Some(list) = child_of_kind(accessor, "statements") {
            let prefix = [PathStep::Body, PathStep::Accessor(i as u32)];
            block(&statement_nodes(list), src, &prefix, &mut out);
        }
    }
    out
}

/// Statements of a `statements` node: named children without comments and
/// directives.
fn statement_nodes(list: Node<'_>) -> Vec<Node<'_>> {
    named_children(list)
        .into_iter()
        .filter(|c| !matches!(c.kind(), "comment" | "multiline_comment" | "directive"))
        .collect()
}

/// A nested block of a statement.
enum Sub<'t> {
    /// A `statements` node: its children are the statements.
    List(Node<'t>),
    /// A single statement (`else if`).
    Single(Node<'t>),
    /// A `switch_entry`: its statements and a trailing `fallthrough`, which
    /// tree-sitter-swift keeps as an anonymous token of the entry.
    Entry(Node<'t>),
}

impl<'t> Sub<'t> {
    fn nodes(&self) -> Vec<Node<'t>> {
        match self {
            Sub::List(n) => statement_nodes(*n),
            Sub::Single(n) => vec![*n],
            Sub::Entry(entry) => {
                let mut nodes = child_of_kind(*entry, "statements")
                    .map(statement_nodes)
                    .unwrap_or_default();
                nodes.extend(
                    children(*entry)
                        .into_iter()
                        .filter(|c| !c.is_named() && c.kind() == "fallthrough"),
                );
                nodes.sort_by_key(|n| n.start_byte());
                nodes
            }
        }
    }

    fn start(&self) -> usize {
        match self {
            Sub::List(n) | Sub::Single(n) | Sub::Entry(n) => n.start_byte(),
        }
    }
}

/// Kinds that cannot be the value of a `return` on the previous line.
fn is_statement_kind(kind: &str) -> bool {
    is_compound_kind(kind)
        || kind.ends_with("_declaration")
        || matches!(
            kind,
            "control_transfer_statement" | "directive" | "fallthrough"
        )
}

/// tree-sitter-swift splits `return` followed by an expression on the next
/// line into two statements; Swift (and SwiftSyntax) reads them as one
/// `return <expression>`. Pairs a bare `return` with that expression, and a
/// `statement_label` with the statement it labels.
fn statement_units<'t>(nodes: &[Node<'t>], src: &[u8]) -> Vec<(Node<'t>, Option<Node<'t>>)> {
    let mut units = Vec::with_capacity(nodes.len());
    let mut i = 0;
    while i < nodes.len() {
        let node = nodes[i];
        let bare_return = node.kind() == "control_transfer_statement"
            && node.named_child_count() == 0
            && text(node, src).trim() == "return";
        // `label:` is a sibling of the statement it labels.
        let label = node.kind() == "statement_label";
        match nodes.get(i + 1) {
            Some(next)
                if label
                    || (bare_return
                        && next.is_named()
                        && !is_statement_kind(next.kind())
                        && defer_closure(*next, src).is_none()) =>
            {
                units.push((node, Some(*next)));
                i += 2;
            }
            _ => {
                units.push((node, None));
                i += 1;
            }
        }
    }
    units
}

/// End of a statement without a directive that tree-sitter-swift attached to
/// it (`return` followed by `#endif` on the next line gets the directive as
/// its result).
fn statement_end(node: Node<'_>) -> usize {
    let kids = children(node);
    match kids.iter().position(|c| c.kind() == "directive") {
        Some(0) => node.start_byte(),
        Some(i) => kids[i - 1].end_byte(),
        None => node.end_byte(),
    }
}

fn block(nodes: &[Node<'_>], src: &[u8], prefix: &[PathStep], out: &mut Vec<RawStatement>) {
    for (i, (node, value)) in statement_units(nodes, src).into_iter().enumerate() {
        let mut path = prefix.to_vec();
        path.push(PathStep::Stmt(i as u32));
        let inner = value.unwrap_or(node);
        let subs = sub_blocks(inner, src);
        out.push(RawStatement {
            path: path.clone(),
            range: node.start_byte()..statement_end(inner),
            compound: !subs.is_empty() || is_compound_kind(inner.kind()),
        });
        for (steps, sub) in subs {
            let mut p = path.clone();
            p.extend(steps);
            block(&sub.nodes(), src, &p, out);
        }
    }
}

fn is_compound_kind(kind: &str) -> bool {
    matches!(
        kind,
        "if_statement"
            | "guard_statement"
            | "for_statement"
            | "while_statement"
            | "repeat_while_statement"
            | "switch_statement"
            | "do_statement"
            | "function_declaration"
    )
}

/// `defer { … }` is parsed as a call of `defer` with a trailing closure.
fn defer_closure<'t>(node: Node<'t>, src: &[u8]) -> Option<Node<'t>> {
    if node.kind() != "call_expression" {
        return None;
    }
    let kids = named_children(node);
    let callee = kids.first()?;
    if callee.kind() != "simple_identifier" || text(*callee, src) != "defer" {
        return None;
    }
    let suffix = kids.get(1).filter(|s| s.kind() == "call_suffix")?;
    child_of_kind(*suffix, "lambda_literal")
}

/// Nested blocks of a statement with the path steps that lead to them, in
/// source order.
fn sub_blocks<'t>(node: Node<'t>, src: &[u8]) -> Vec<(Vec<PathStep>, Sub<'t>)> {
    let mut subs: Vec<(Vec<PathStep>, Sub<'t>)> = Vec::new();
    // Nodes that are blocks of this statement: the closure search does not
    // enter them.
    let mut handled: Vec<usize> = Vec::new();
    match node.kind() {
        "if_statement" => {
            let mut seen_else = false;
            for c in named_children(node) {
                match c.kind() {
                    "else" => seen_else = true,
                    "statements" => {
                        let step = if seen_else {
                            PathStep::IfElse
                        } else {
                            PathStep::IfThen
                        };
                        subs.push((vec![step], Sub::List(c)));
                        handled.push(c.id());
                    }
                    "if_statement" if seen_else => {
                        subs.push((vec![PathStep::IfElse], Sub::Single(c)));
                        handled.push(c.id());
                    }
                    _ => {}
                }
            }
        }
        "guard_statement" => {
            for c in named_children(node) {
                if c.kind() == "statements" {
                    subs.push((vec![PathStep::GuardElse], Sub::List(c)));
                    handled.push(c.id());
                }
            }
        }
        "for_statement" | "while_statement" | "repeat_while_statement" => {
            for c in named_children(node) {
                if c.kind() == "statements" {
                    subs.push((vec![PathStep::LoopBody], Sub::List(c)));
                    handled.push(c.id());
                }
            }
        }
        "switch_statement" => {
            let entries = named_children(node)
                .into_iter()
                .filter(|c| c.kind() == "switch_entry");
            for (i, entry) in entries.enumerate() {
                handled.push(entry.id());
                let sub = Sub::Entry(entry);
                if !sub.nodes().is_empty() {
                    subs.push((vec![PathStep::Case(i as u32)], sub));
                }
            }
        }
        "do_statement" => {
            let mut catches = 0u32;
            for c in named_children(node) {
                match c.kind() {
                    "statements" => {
                        subs.push((vec![PathStep::DoBody], Sub::List(c)));
                        handled.push(c.id());
                    }
                    "catch_block" => {
                        handled.push(c.id());
                        if let Some(list) = child_of_kind(c, "statements") {
                            subs.push((vec![PathStep::Catch(catches)], Sub::List(list)));
                        }
                        catches += 1;
                    }
                    _ => {}
                }
            }
        }
        "function_declaration" => {
            if let Some(body) = node.child_by_field_name("body") {
                handled.push(body.id());
                if let Some(list) = child_of_kind(body, "statements") {
                    subs.push((vec![PathStep::Body], Sub::List(list)));
                }
            }
        }
        _ => {
            if let Some(lambda) = defer_closure(node, src) {
                handled.push(lambda.id());
                if let Some(list) = child_of_kind(lambda, "statements") {
                    subs.push((vec![PathStep::DeferBody], Sub::List(list)));
                }
            }
        }
    }
    // Closures of the statement outside its blocks.
    let mut closures = Vec::new();
    find_closures(node, &handled, &mut closures);
    for (i, lambda) in closures.into_iter().enumerate() {
        if let Some(list) = child_of_kind(lambda, "statements") {
            subs.push((vec![PathStep::Closure(i as u32)], Sub::List(list)));
        }
    }
    subs.sort_by_key(|(_, s)| s.start());
    subs
}

fn find_closures<'t>(node: Node<'t>, handled: &[usize], out: &mut Vec<Node<'t>>) {
    for c in named_children(node) {
        if handled.contains(&c.id()) {
            continue;
        }
        match c.kind() {
            "lambda_literal" => out.push(c),
            // A local function's body belongs to the function, a local
            // type's members to the type.
            "function_body" | "class_declaration" | "protocol_declaration" => {}
            _ => find_closures(c, handled, out),
        }
    }
}
