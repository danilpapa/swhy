// swhy-swiftsyntax: the SwiftSyntax fallback of swhy (docs/TZ.md, «Риски и
// запасные варианты»: «Вспомогательная утилита на SwiftSyntax (`swhy-swiftsyntax`,
// Swift CLI), которую ядро вызывает как процесс и получает JSON символов. Только
// для файлов с ошибками»). See docs/decisions.md ADR-15.
//
// Reads Swift source from stdin, writes one JSON object to stdout:
//
//     {"has_error": false, "symbols": [ {container, name, kind, range,
//      signature, body, params, decl_only, in_extension, conditional,
//      degraded, statements: [{path, range, compound}]} ]}
//
// Byte ranges are UTF-8 offsets into the input. The walk mirrors
// crates/swhy-core/src/parse/swift.rs (tree-sitter front-end): the same
// declarations, keys, ranges and statement paths for the same code.

import Foundation
import SwiftParser
import SwiftSyntax

// MARK: - Output

enum Step: Encodable, Equatable {
    case body, stmt(Int), ifThen, ifElse, guardElse, loopBody, caseN(Int), doBody, catchN(Int)
    case deferBody, closure(Int), accessor(Int)

    func encode(to encoder: Encoder) throws {
        var single = encoder.singleValueContainer()
        switch self {
        case .body: try single.encode("body")
        case .ifThen: try single.encode("if_then")
        case .ifElse: try single.encode("if_else")
        case .guardElse: try single.encode("guard_else")
        case .loopBody: try single.encode("loop_body")
        case .doBody: try single.encode("do_body")
        case .deferBody: try single.encode("defer_body")
        case .stmt(let n): try single.encode(["stmt": n])
        case .caseN(let n): try single.encode(["case": n])
        case .catchN(let n): try single.encode(["catch": n])
        case .closure(let n): try single.encode(["closure": n])
        case .accessor(let n): try single.encode(["accessor": n])
        }
    }
}

struct Param: Encodable {
    let label: String
    let name: String
    let type: String
}

struct Statement: Encodable {
    let path: [Step]
    let range: [Int]
    let compound: Bool
}

struct Symbol: Encodable {
    let container: [String]
    let name: String
    let kind: String
    let range: [Int]
    let signature: [[Int]]
    let body: [Int]?
    let params: [Param]
    let decl_only: Bool
    let in_extension: Bool
    let conditional: [String]
    let degraded: Bool
    let statements: [Statement]
}

struct Output: Encodable {
    let has_error: Bool
    let symbols: [Symbol]
}

// MARK: - Helpers

func start(_ n: some SyntaxProtocol) -> Int { n.positionAfterSkippingLeadingTrivia.utf8Offset }
func end(_ n: some SyntaxProtocol) -> Int { n.endPositionBeforeTrailingTrivia.utf8Offset }
func range(_ n: some SyntaxProtocol) -> [Int] { [start(n), end(n)] }

func collapse(_ s: String) -> String {
    s.split(whereSeparator: { $0.isWhitespace }).joined(separator: " ")
}

struct Ctx {
    var container: [String] = []
    var inExtension = false
    var inProtocol = false
    var conditional: [String] = []
}

/// `#if` branch texts in the format of the tree-sitter front-end:
/// `#if DEBUG`, `#if DEBUG / #else`, `#if A / #elseif B`.
func branchTexts(_ decl: IfConfigDeclSyntax) -> [String] {
    var texts: [String] = []
    var open = ""
    for (i, clause) in decl.clauses.enumerated() {
        var t = clause.poundKeyword.text
        if let c = clause.condition { t += " " + c.trimmedDescription }
        t = collapse(t)
        if i == 0 {
            open = t
            texts.append(t)
        } else {
            texts.append("\(open) / \(t)")
        }
    }
    return texts
}

// MARK: - Declarations

final class Walker {
    var symbols: [Symbol] = []

    func members(_ items: [Syntax], _ ctx: Ctx) {
        for item in items { declaration(item, ctx) }
    }

    func declaration(_ node: Syntax, _ ctx: Ctx) {
        if let d = node.as(IfConfigDeclSyntax.self) {
            for (clause, text) in zip(d.clauses, branchTexts(d)) {
                var inner = ctx
                inner.conditional.append(text)
                guard let elements = clause.elements else { continue }
                switch elements {
                case .decls(let list): members(list.map { Syntax($0.decl) }, inner)
                case .statements(let list): members(list.map { Syntax($0.item) }, inner)
                default: break
                }
            }
            return
        }
        if let d = node.as(ClassDeclSyntax.self) {
            typeDecl(node, d.name.text, d.memberBlock, ctx, protocolBody: false)
        } else if let d = node.as(StructDeclSyntax.self) {
            typeDecl(node, d.name.text, d.memberBlock, ctx, protocolBody: false)
        } else if let d = node.as(EnumDeclSyntax.self) {
            typeDecl(node, d.name.text, d.memberBlock, ctx, protocolBody: false)
        } else if let d = node.as(ActorDeclSyntax.self) {
            typeDecl(node, d.name.text, d.memberBlock, ctx, protocolBody: false)
        } else if let d = node.as(ProtocolDeclSyntax.self) {
            typeDecl(node, d.name.text, d.memberBlock, ctx, protocolBody: true)
        } else if let d = node.as(ExtensionDeclSyntax.self) {
            var inner = ctx
            inner.container = typePath(d.extendedType)
            inner.inExtension = true
            inner.inProtocol = false
            members(d.memberBlock.members.map { Syntax($0.decl) }, inner)
        } else if let d = node.as(FunctionDeclSyntax.self) {
            let ps = params(d.signature.parameterClause.parameters)
            let kind = ctx.container.isEmpty ? "function" : "method"
            add(node, ctx, name: "\(d.name.text)(\(labels(ps)))", kind: kind,
                body: d.body.map(Syntax.init), params: ps,
                statements: d.body.map { blockStatements($0.statements, [.body]) } ?? [])
        } else if let d = node.as(InitializerDeclSyntax.self) {
            let ps = params(d.signature.parameterClause.parameters)
            add(node, ctx, name: "init(\(labels(ps)))", kind: "init",
                body: d.body.map(Syntax.init), params: ps,
                statements: d.body.map { blockStatements($0.statements, [.body]) } ?? [])
        } else if let d = node.as(DeinitializerDeclSyntax.self) {
            add(node, ctx, name: "deinit", kind: "deinit",
                body: d.body.map(Syntax.init), params: [],
                statements: d.body.map { blockStatements($0.statements, [.body]) } ?? [])
        } else if let d = node.as(SubscriptDeclSyntax.self) {
            let ps = params(d.parameterClause.parameters)
            add(node, ctx, name: "subscript(\(labels(ps)))", kind: "subscript",
                body: d.accessorBlock.map(Syntax.init), params: ps,
                statements: d.accessorBlock.map(accessorStatements) ?? [])
        } else if let d = node.as(VariableDeclSyntax.self) {
            variable(node, d, ctx)
        } else if let d = node.as(AssociatedTypeDeclSyntax.self) {
            add(node, ctx, name: d.name.text, kind: "type", body: nil, params: [], statements: [])
        }
    }

    func typePath(_ t: TypeSyntax) -> [String] {
        if let i = t.as(IdentifierTypeSyntax.self) { return [i.name.text] }
        if let m = t.as(MemberTypeSyntax.self) { return typePath(m.baseType) + [m.name.text] }
        let text = t.trimmedDescription
        return [String(text.split(separator: "<").first ?? Substring(text)).trimmingCharacters(in: .whitespaces)]
    }

    func typeDecl(_ node: Syntax, _ name: String, _ body: MemberBlockSyntax, _ ctx: Ctx, protocolBody: Bool) {
        var typeCtx = ctx
        typeCtx.inProtocol = false
        add(node, typeCtx, name: name, kind: "type", body: Syntax(body), params: [], statements: [])
        var inner = ctx
        inner.container.append(name)
        inner.inExtension = false
        inner.inProtocol = protocolBody
        members(body.members.map { Syntax($0.decl) }, inner)
    }

    func params(_ list: FunctionParameterListSyntax) -> [Param] {
        list.map { p in
            let name = (p.secondName ?? p.firstName).text
            return Param(label: p.firstName.text, name: name, type: p.type.trimmedDescription)
        }
    }

    func labels(_ ps: [Param]) -> String { ps.map { "\($0.label):" }.joined() }

    func add(_ node: Syntax, _ ctx: Ctx, name: String, kind: String, body: Syntax?, params: [Param],
             statements: [Statement]) {
        let requirement = ctx.inProtocol
        let signature: [[Int]] = requirement || body == nil
            ? [range(node)] : [[start(node), start(body!)]]
        symbols.append(Symbol(
            container: ctx.container, name: name, kind: requirement ? "type" : kind,
            range: range(node), signature: signature,
            body: requirement ? nil : body.map(range), params: params,
            decl_only: requirement, in_extension: ctx.inExtension,
            conditional: ctx.conditional, degraded: node.hasError,
            statements: requirement ? [] : statements))
    }

    func variable(_ node: Syntax, _ d: VariableDeclSyntax, _ ctx: Ctx) {
        guard let first = d.bindings.first else { return }
        let head = [start(node), start(first.pattern)]
        for binding in d.bindings {
            guard let ident = binding.pattern.as(IdentifierPatternSyntax.self) else { continue }
            let sigEnd = binding.typeAnnotation.map(end) ?? end(binding.pattern)
            var body: [Int]? = nil
            if let v = binding.initializer?.value { body = range(v) }
            if let a = binding.accessorBlock {
                body = [body?[0] ?? start(a), end(a)]
            }
            let statements = binding.accessorBlock.map(accessorStatements) ?? []
            let requirement = ctx.inProtocol
            symbols.append(Symbol(
                container: ctx.container, name: ident.identifier.text,
                kind: requirement ? "type" : "property",
                range: range(node),
                signature: requirement ? [range(node)] : [head, [start(binding.pattern), sigEnd]],
                body: requirement ? nil : body, params: [],
                decl_only: requirement, in_extension: ctx.inExtension,
                conditional: ctx.conditional, degraded: node.hasError,
                statements: requirement ? [] : statements))
        }
    }

    // MARK: - Statements

    func accessorStatements(_ block: AccessorBlockSyntax) -> [Statement] {
        switch block.accessors {
        case .getter(let list):
            return blockStatements(list, [.body])
        case .accessors(let list):
            var out: [Statement] = []
            for (i, accessor) in list.enumerated() {
                if let b = accessor.body {
                    out += blockStatements(b.statements, [.body, .accessor(i)])
                }
            }
            return out
        }
    }

    /// Statement nodes of a block; `#if` clauses are flattened, as the flat
    /// `directive` siblings of tree-sitter.
    func statementNodes(_ list: CodeBlockItemListSyntax) -> [Syntax] {
        var out: [Syntax] = []
        for item in list {
            if let ic = item.item.as(IfConfigDeclSyntax.self) {
                for clause in ic.clauses {
                    if case .statements(let inner)? = clause.elements {
                        out += statementNodes(inner)
                    }
                }
            } else {
                out.append(Syntax(item.item))
            }
        }
        return out
    }

    func blockStatements(_ list: CodeBlockItemListSyntax, _ prefix: [Step]) -> [Statement] {
        var out: [Statement] = []
        walkBlock(statementNodes(list), prefix, &out)
        return out
    }

    func walkBlock(_ nodes: [Syntax], _ prefix: [Step], _ out: inout [Statement]) {
        for (i, node) in nodes.enumerated() {
            let path = prefix + [.stmt(i)]
            let subs = subBlocks(node)
            out.append(Statement(path: path, range: range(node),
                                 compound: !subs.isEmpty || isCompound(node)))
            for (steps, nodes) in subs {
                walkBlock(nodes, path + steps, &out)
            }
        }
    }

    /// The statement itself: an expression statement gives its expression,
    /// a labeled statement the statement it labels.
    func unwrap(_ node: Syntax) -> Syntax {
        if let e = node.as(ExpressionStmtSyntax.self) { return Syntax(e.expression) }
        if let l = node.as(LabeledStmtSyntax.self) { return unwrap(Syntax(l.statement)) }
        return node
    }

    func isCompound(_ node: Syntax) -> Bool {
        let n = unwrap(node)
        return n.is(IfExprSyntax.self) || n.is(GuardStmtSyntax.self) || n.is(ForStmtSyntax.self)
            || n.is(WhileStmtSyntax.self) || n.is(RepeatStmtSyntax.self) || n.is(SwitchExprSyntax.self)
            || n.is(DoStmtSyntax.self) || n.is(FunctionDeclSyntax.self)
    }

    /// Nested blocks of a statement in source order with the steps to them.
    func subBlocks(_ statement: Syntax) -> [([Step], [Syntax])] {
        let node = unwrap(statement)
        var subs: [(Int, [Step], [Syntax])] = []
        var handled: Set<SyntaxIdentifier> = []
        func list(_ b: CodeBlockSyntax, _ steps: [Step]) {
            handled.insert(b.id)
            subs.append((start(b), steps, statementNodes(b.statements)))
        }
        if let s = node.as(IfExprSyntax.self) {
            list(s.body, [.ifThen])
            switch s.elseBody {
            case .codeBlock(let b)?: list(b, [.ifElse])
            case .ifExpr(let nested)?:
                handled.insert(nested.id)
                subs.append((start(nested), [.ifElse], [Syntax(nested)]))
            case nil: break
            }
        } else if let s = node.as(GuardStmtSyntax.self) {
            list(s.body, [.guardElse])
        } else if let s = node.as(ForStmtSyntax.self) {
            list(s.body, [.loopBody])
        } else if let s = node.as(WhileStmtSyntax.self) {
            list(s.body, [.loopBody])
        } else if let s = node.as(RepeatStmtSyntax.self) {
            list(s.body, [.loopBody])
        } else if let s = node.as(SwitchExprSyntax.self) {
            // `#if` around cases is flattened, as the flat directives of
            // tree-sitter.
            for (i, c) in switchCases(s.cases).enumerated() {
                handled.insert(c.id)
                subs.append((start(c), [.caseN(i)], statementNodes(c.statements)))
            }
            for element in s.cases {
                if case .ifConfigDecl(let d) = element { handled.insert(d.id) }
            }
        } else if let s = node.as(DoStmtSyntax.self) {
            list(s.body, [.doBody])
            for (i, c) in s.catchClauses.enumerated() {
                handled.insert(c.id)
                subs.append((start(c.body), [.catchN(i)], statementNodes(c.body.statements)))
            }
        } else if let s = node.as(DeferStmtSyntax.self) {
            list(s.body, [.deferBody])
        } else if let s = node.as(FunctionDeclSyntax.self), let b = s.body {
            list(b, [.body])
        }
        var closures: [ClosureExprSyntax] = []
        findClosures(Syntax(node), handled, &closures)
        for (i, c) in closures.enumerated() {
            subs.append((start(c), [.closure(i)], statementNodes(c.statements)))
        }
        // Empty blocks have no statements; drop them, as tree-sitter has no
        // `statements` node for them.
        return subs.filter { !$0.2.isEmpty }.sorted { $0.0 < $1.0 }.map { ($0.1, $0.2) }
    }

    func switchCases(_ list: SwitchCaseListSyntax) -> [SwitchCaseSyntax] {
        var out: [SwitchCaseSyntax] = []
        for element in list {
            switch element {
            case .switchCase(let c): out.append(c)
            case .ifConfigDecl(let d):
                for clause in d.clauses {
                    if case .switchCases(let inner)? = clause.elements { out += switchCases(inner) }
                }
            }
        }
        return out
    }

    func findClosures(_ node: Syntax, _ handled: Set<SyntaxIdentifier>, _ out: inout [ClosureExprSyntax]) {
        for child in node.children(viewMode: .sourceAccurate) {
            if handled.contains(child.id) { continue }
            if let c = child.as(ClosureExprSyntax.self) {
                out.append(c)
                continue
            }
            // A local function's body belongs to the function, a local
            // type's members to the type.
            if child.is(CodeBlockSyntax.self),
               let parent = child.parent,
               parent.is(FunctionDeclSyntax.self) || parent.is(InitializerDeclSyntax.self)
                   || parent.is(DeinitializerDeclSyntax.self) { continue }
            if child.is(MemberBlockSyntax.self) { continue }
            findClosures(child, handled, &out)
        }
    }
}

// MARK: - Main

func analyze(_ bytes: [UInt8]) -> Output {
    let tree = bytes.withUnsafeBufferPointer { Parser.parse(source: $0) }
    let walker = Walker()
    walker.members(tree.statements.map { Syntax($0.item) }, Ctx())
    return Output(has_error: tree.hasError, symbols: walker.symbols)
}

let encoder = JSONEncoder()
encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]

let input = FileHandle.standardInput.readDataToEndOfFile()
do {
    let data = try encoder.encode(analyze([UInt8](input)))
    FileHandle.standardOutput.write(data)
    FileHandle.standardOutput.write(Data([0x0A]))
} catch {
    FileHandle.standardError.write(Data("swhy-swiftsyntax: \(error)\n".utf8))
    exit(1)
}
