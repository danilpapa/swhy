//! tree-sitter-objc front-end: classes, categories, protocols, methods and
//! statements of an Objective-C file (`.m`, `.h`, `.mm`).
//!
//! Follows «tree-sitter-objc: методы» of docs/TZ.md: `method_definition` and
//! `method_declaration` have no fields; their children are positional:
//! `method_type`, then selector pieces (`identifier`) alternating with
//! `method_parameter`. The `-` / `+` sign is an anonymous token. A category
//! is not part of the key: `objc:CardsController.-reload`.

use tree_sitter::Node;

use super::{RawParam, RawStatement, RawSymbol, swift::Directives};
use crate::model::{PathStep, SymbolKind};

#[derive(Clone, Default)]
struct Ctx {
    container: Vec<String>,
    in_extension: bool,
    decl_only: bool,
    conditional: Vec<String>,
}

fn text<'a>(node: Node<'_>, src: &'a [u8]) -> &'a str {
    node.utf8_text(src).unwrap_or("")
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

/// Parses pre-processed source (see [`super::objc_prepass`]); offsets are
/// those of the original file.
pub fn parse(parser: &mut tree_sitter::Parser, src: &[u8]) -> (Vec<RawSymbol>, bool) {
    let Some(tree) = parser.parse(src, None) else {
        return (Vec::new(), true);
    };
    let root = tree.root_node();
    let mut out = Vec::new();
    top_level(root, src, &Ctx::default(), &mut out);
    (out, root.has_error())
}

/// First line of a preprocessor node: `#if DEBUG`, `#ifdef X`, `#else`.
fn first_line(node: Node<'_>, src: &[u8]) -> String {
    super::swift::directive_text(text(node, src).lines().next().unwrap_or(""))
}

/// Calls `f` for every member of a preprocessor conditional with the branch
/// added to the context: `#if X` for the first branch, `#if X / #else` for
/// the others.
fn conditional_members<'t>(
    node: Node<'t>,
    src: &[u8],
    ctx: &Ctx,
    f: &mut dyn FnMut(Node<'t>, &Ctx),
) {
    let mut directives = Directives::default();
    directives.apply(&first_line(node, src));
    let mut branch = node;
    loop {
        let mut inner = ctx.clone();
        inner.conditional.extend(directives.current());
        let mut alternative = None;
        for (i, c) in children(branch).into_iter().enumerate() {
            match branch.field_name_for_child(i as u32) {
                Some("condition") | Some("name") => {}
                Some("alternative") => alternative = Some(c),
                _ if c.is_named() => f(c, &inner),
                _ => {}
            }
        }
        match alternative {
            Some(alt) => {
                directives.apply(&first_line(alt, src));
                branch = alt;
            }
            None => break,
        }
    }
}

fn is_preproc_conditional(kind: &str) -> bool {
    matches!(
        kind,
        "preproc_if" | "preproc_ifdef" | "preproc_elif" | "preproc_elifdef" | "preproc_else"
    )
}

fn top_level(list: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    for node in named_children(list) {
        declaration(node, src, ctx, out);
    }
}

/// Class name: the first `identifier` child that is not a field
/// (`superclass`, `category`).
fn class_name<'a>(node: Node<'_>, src: &'a [u8]) -> Option<&'a str> {
    children(node)
        .into_iter()
        .enumerate()
        .find(|(i, c)| c.kind() == "identifier" && node.field_name_for_child(*i as u32).is_none())
        .map(|(_, c)| text(c, src))
}

/// Category or class extension: `@interface X (Name)` / `@interface X ()`.
fn is_category(node: Node<'_>) -> bool {
    node.child_by_field_name("category").is_some() || children(node).iter().any(|c| c.kind() == "(")
}

/// Start of the members of a class node: the first child after the header.
fn members_start(node: Node<'_>) -> usize {
    children(node)
        .into_iter()
        .find(|c| {
            matches!(
                c.kind(),
                "implementation_definition"
                    | "instance_variables"
                    | "method_declaration"
                    | "property_declaration"
                    | "declaration"
                    | "@end"
            ) || is_preproc_conditional(c.kind())
        })
        .map_or(node.end_byte(), |c| c.start_byte())
}

fn type_symbol(node: Node<'_>, name: &str, ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    let start = members_start(node);
    out.push(RawSymbol {
        container: ctx.container.clone(),
        name: name.to_string(),
        kind: SymbolKind::Type,
        range: node.byte_range(),
        signature: vec![node.start_byte()..start],
        body: Some(start..node.end_byte()),
        params: Vec::new(),
        decl_only: ctx.decl_only,
        in_extension: false,
        conditional: ctx.conditional.clone(),
        degraded: node.has_error(),
        statements: Vec::new(),
    });
}

fn declaration(node: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    match node.kind() {
        "class_interface" | "class_implementation" | "protocol_declaration" => {
            let Some(name) = class_name(node, src) else {
                return;
            };
            let interface = node.kind() != "class_implementation";
            let category = node.kind() != "protocol_declaration" && is_category(node);
            let outer = Ctx {
                decl_only: interface,
                ..ctx.clone()
            };
            if !category {
                type_symbol(node, name, &outer, out);
            }
            let mut container = ctx.container.clone();
            container.push(name.to_string());
            let inner = Ctx {
                container,
                in_extension: category,
                decl_only: interface,
                conditional: ctx.conditional.clone(),
            };
            class_members(node, src, &inner, out);
        }
        "function_definition" => function(node, src, ctx, out),
        kind if is_preproc_conditional(kind) => {
            conditional_members(node, src, ctx, &mut |c, inner| {
                declaration(c, src, inner, out)
            });
        }
        "linkage_specification" | "declaration_list" => {
            for c in named_children(node) {
                declaration(c, src, ctx, out);
            }
        }
        _ => {}
    }
}

fn class_members(node: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    for c in named_children(node) {
        member(c, src, ctx, out);
    }
}

fn member(node: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    match node.kind() {
        "method_declaration" | "method_definition" => method(node, src, ctx, out),
        "property_declaration" => property(node, src, ctx, out),
        // `@optional` / `@required` sections of a protocol.
        "implementation_definition" | "qualified_protocol_interface_declaration" => {
            for c in named_children(node) {
                member(c, src, ctx, out);
            }
        }
        // A C function inside `@implementation` is still global.
        "function_definition" => function(node, src, &Ctx::default_with(ctx), out),
        kind if is_preproc_conditional(kind) => {
            conditional_members(node, src, ctx, &mut |c, inner| member(c, src, inner, out));
        }
        _ => {}
    }
}

impl Ctx {
    /// Global context that keeps the conditional compilation of `ctx`.
    fn default_with(ctx: &Ctx) -> Ctx {
        Ctx {
            conditional: ctx.conditional.clone(),
            ..Ctx::default()
        }
    }
}

/// Selector and parameters of a method: `loadCardsWithId:completion:`.
fn selector(node: Node<'_>, src: &[u8]) -> (String, Vec<RawParam>) {
    let mut sel = String::new();
    let mut params = Vec::new();
    let mut pending: Option<String> = None;
    for c in named_children(node) {
        match c.kind() {
            "identifier" => {
                if let Some(p) = pending.replace(text(c, src).to_string()) {
                    // Two pieces in a row: the earlier one had no parameter.
                    sel.push_str(&p);
                }
            }
            "method_parameter" | "keyword_declarator" => {
                let piece = pending.take().unwrap_or_default();
                sel.push_str(&piece);
                sel.push(':');
                let name = named_children(c)
                    .into_iter()
                    .rfind(|x| x.kind() == "identifier")
                    .map(|x| text(x, src).to_string())
                    .unwrap_or_default();
                let type_text = child_of_kind(c, "method_type")
                    .map(|t| text(t, src).trim_matches(['(', ')']).to_string())
                    .unwrap_or_default();
                params.push(RawParam {
                    label: piece,
                    name,
                    type_text,
                });
            }
            _ => {}
        }
    }
    if params.is_empty()
        && let Some(p) = pending
    {
        sel.push_str(&p);
    }
    (sel, params)
}

fn method(node: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    let sign = children(node)
        .into_iter()
        .find(|c| !c.is_named() && matches!(c.kind(), "-" | "+"))
        .map_or("-", |c| c.kind());
    let (sel, params) = selector(node, src);
    if sel.is_empty() {
        return;
    }
    let body = child_of_kind(node, "compound_statement");
    let statements = body
        .map(|b| {
            let mut out = Vec::new();
            block(&statement_nodes(b), &[PathStep::Body], &mut out);
            out
        })
        .unwrap_or_default();
    out.push(RawSymbol {
        container: ctx.container.clone(),
        name: format!("{sign}{sel}"),
        kind: SymbolKind::ObjCMethod,
        range: node.byte_range(),
        signature: match body {
            Some(b) => vec![node.start_byte()..b.start_byte()],
            None => vec![node.byte_range()],
        },
        body: body.map(|b| b.byte_range()),
        params,
        decl_only: body.is_none(),
        in_extension: ctx.in_extension,
        conditional: ctx.conditional.clone(),
        degraded: node.has_error(),
        statements,
    });
}

/// Name of the declarator: `*name`, `name`, `(^name)(…)`.
fn declarator_name<'a>(node: Node<'_>, src: &'a [u8]) -> Option<&'a str> {
    match node.kind() {
        "identifier" | "field_identifier" => Some(text(node, src)),
        _ => {
            if let Some(d) = node.child_by_field_name("declarator") {
                return declarator_name(d, src);
            }
            named_children(node)
                .into_iter()
                .find_map(|c| declarator_name(c, src))
        }
    }
}

fn property(node: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    let Some(decl) = child_of_kind(node, "struct_declaration") else {
        return;
    };
    for d in named_children(decl)
        .into_iter()
        .filter(|c| c.kind() == "struct_declarator")
    {
        let Some(name) = declarator_name(d, src) else {
            continue;
        };
        out.push(RawSymbol {
            container: ctx.container.clone(),
            name: name.to_string(),
            kind: SymbolKind::Property,
            range: node.byte_range(),
            signature: vec![node.byte_range()],
            body: None,
            params: Vec::new(),
            decl_only: true,
            in_extension: ctx.in_extension,
            conditional: ctx.conditional.clone(),
            degraded: node.has_error(),
            statements: Vec::new(),
        });
    }
}

/// A C function: `objc:<global>.helper(_:)`, one `_:` per parameter
/// (docs/decisions.md ADR-16).
fn function(node: Node<'_>, src: &[u8], ctx: &Ctx, out: &mut Vec<RawSymbol>) {
    let Some(mut d) = node.child_by_field_name("declarator") else {
        return;
    };
    // Descend through pointer declarators to the function declarator.
    while d.kind() != "function_declarator" {
        match d.child_by_field_name("declarator") {
            Some(inner) => d = inner,
            None => return,
        }
    }
    let Some(name) = d
        .child_by_field_name("declarator")
        .and_then(|n| declarator_name(n, src))
    else {
        return;
    };
    let params: Vec<RawParam> = d
        .child_by_field_name("parameters")
        .map(|list| {
            named_children(list)
                .into_iter()
                .filter(|p| p.kind() == "parameter_declaration")
                .filter(|p| text(*p, src).trim() != "void")
                .map(|p| RawParam {
                    label: "_".to_string(),
                    name: p
                        .child_by_field_name("declarator")
                        .and_then(|x| declarator_name(x, src))
                        .unwrap_or("")
                        .to_string(),
                    type_text: p
                        .child_by_field_name("type")
                        .map(|t| text(t, src).to_string())
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    let body = node.child_by_field_name("body");
    let statements = body
        .map(|b| {
            let mut out = Vec::new();
            block(&statement_nodes(b), &[PathStep::Body], &mut out);
            out
        })
        .unwrap_or_default();
    let labels: String = params.iter().map(|_| "_:").collect();
    out.push(RawSymbol {
        container: Vec::new(),
        name: format!("{name}({labels})"),
        kind: SymbolKind::Function,
        range: node.byte_range(),
        signature: match body {
            Some(b) => vec![node.start_byte()..b.start_byte()],
            None => vec![node.byte_range()],
        },
        body: body.map(|b| b.byte_range()),
        params,
        decl_only: body.is_none(),
        in_extension: false,
        conditional: ctx.conditional.clone(),
        degraded: node.has_error(),
        statements,
    });
}

fn is_trivia(kind: &str) -> bool {
    matches!(kind, "comment")
}

/// Statements of a compound statement. Preprocessor conditionals are
/// flattened: their statements continue the numbering of the block, as the
/// flat `directive` siblings do in Swift.
fn statement_nodes(block: Node<'_>) -> Vec<Node<'_>> {
    let mut out = Vec::new();
    for c in named_children(block) {
        if is_trivia(c.kind()) {
            continue;
        }
        if is_preproc_conditional(c.kind()) {
            flatten_preproc(c, &mut out);
        } else if !c.kind().starts_with("preproc_") {
            out.push(c);
        }
    }
    out
}

fn flatten_preproc<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
    for (i, c) in children(node).into_iter().enumerate() {
        match node.field_name_for_child(i as u32) {
            Some("condition") | Some("name") => {}
            Some("alternative") => flatten_preproc(c, out),
            _ if c.is_named() && !is_trivia(c.kind()) => {
                if is_preproc_conditional(c.kind()) {
                    flatten_preproc(c, out);
                } else if !c.kind().starts_with("preproc_") {
                    out.push(c);
                }
            }
            _ => {}
        }
    }
}

/// A branch body: a compound statement gives its statements, any other
/// statement is the single statement of the branch.
fn branch(node: Node<'_>) -> Vec<Node<'_>> {
    if node.kind() == "compound_statement" {
        statement_nodes(node)
    } else {
        vec![node]
    }
}

fn block(nodes: &[Node<'_>], prefix: &[PathStep], out: &mut Vec<RawStatement>) {
    for (i, node) in nodes.iter().enumerate() {
        let mut path = prefix.to_vec();
        path.push(PathStep::Stmt(i as u32));
        let subs = sub_blocks(*node);
        out.push(RawStatement {
            path: path.clone(),
            range: node.byte_range(),
            compound: !subs.is_empty(),
        });
        for (steps, _, nodes) in subs {
            let mut p = path.clone();
            p.extend(steps);
            block(&nodes, &p, out);
        }
    }
}

type Subs<'t> = Vec<(Vec<PathStep>, usize, Vec<Node<'t>>)>;

fn sub_blocks(node: Node<'_>) -> Subs<'_> {
    let mut subs: Subs<'_> = Vec::new();
    let mut handled: Vec<usize> = Vec::new();
    match node.kind() {
        "if_statement" => {
            if let Some(c) = node.child_by_field_name("consequence") {
                handled.push(c.id());
                subs.push((vec![PathStep::IfThen], c.start_byte(), branch(c)));
            }
            if let Some(alt) = node.child_by_field_name("alternative") {
                handled.push(alt.id());
                if let Some(s) = named_children(alt)
                    .into_iter()
                    .find(|c| !is_trivia(c.kind()))
                {
                    subs.push((vec![PathStep::IfElse], s.start_byte(), branch(s)));
                }
            }
        }
        "for_statement" | "for_in_statement" | "while_statement" | "do_statement" => {
            if let Some(b) = node.child_by_field_name("body") {
                handled.push(b.id());
                subs.push((vec![PathStep::LoopBody], b.start_byte(), branch(b)));
            }
        }
        "switch_statement" => {
            if let Some(body) = node.child_by_field_name("body") {
                handled.push(body.id());
                let cases = named_children(body)
                    .into_iter()
                    .filter(|c| c.kind() == "case_statement");
                for (i, case) in cases.enumerate() {
                    let stmts: Vec<Node<'_>> = children(case)
                        .into_iter()
                        .enumerate()
                        .filter(|(j, c)| {
                            c.is_named()
                                && case.field_name_for_child(*j as u32) != Some("value")
                                && !is_trivia(c.kind())
                        })
                        .map(|(_, c)| c)
                        .collect();
                    subs.push((vec![PathStep::Case(i as u32)], case.start_byte(), stmts));
                }
            }
        }
        "try_statement" => {
            let mut catches = 0u32;
            for c in named_children(node) {
                match c.kind() {
                    "compound_statement" => {
                        handled.push(c.id());
                        subs.push((vec![PathStep::DoBody], c.start_byte(), branch(c)));
                    }
                    "catch_clause" | "finally_clause" => {
                        handled.push(c.id());
                        if let Some(b) = child_of_kind(c, "compound_statement") {
                            let step = if c.kind() == "catch_clause" {
                                let s = PathStep::Catch(catches);
                                catches += 1;
                                s
                            } else {
                                PathStep::Finally
                            };
                            subs.push((vec![step], b.start_byte(), branch(b)));
                        }
                    }
                    _ => {}
                }
            }
        }
        "compound_statement" => {
            handled.push(node.id());
            subs.push((vec![PathStep::Nested], node.start_byte(), branch(node)));
        }
        "synchronized_statement" | "autoreleasepool_statement" => {
            if let Some(b) = child_of_kind(node, "compound_statement") {
                handled.push(b.id());
                subs.push((vec![PathStep::Nested], b.start_byte(), branch(b)));
            }
        }
        _ => {}
    }
    if node.kind() != "compound_statement" {
        let mut blocks = Vec::new();
        find_blocks(node, &handled, &mut blocks);
        for (i, b) in blocks.into_iter().enumerate() {
            if let Some(body) = child_of_kind(b, "compound_statement") {
                subs.push((
                    vec![PathStep::Closure(i as u32)],
                    body.start_byte(),
                    branch(body),
                ));
            }
        }
    }
    subs.sort_by_key(|(_, start, _)| *start);
    subs
}

fn find_blocks<'t>(node: Node<'t>, handled: &[usize], out: &mut Vec<Node<'t>>) {
    for c in named_children(node) {
        if handled.contains(&c.id()) {
            continue;
        }
        if c.kind() == "block_literal" {
            out.push(c);
        } else {
            find_blocks(c, handled, out);
        }
    }
}
