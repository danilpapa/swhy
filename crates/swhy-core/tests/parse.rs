//! E2: parsing and symbol keys. Acceptance criterion of docs/TZ.md: «Табличный
//! тест на каждый пример из таблицы ключей и на все подводные камни
//! tree-sitter из раздела стека (поле `name` у типов, subscript без имени,
//! extension в другом файле, `#if`).»
//!
//! The sources come from the fixture `fx-parse` (fixtures/fx-parse.sh); the
//! expected keys, kinds and lines are written out by hand from that script.

use std::{collections::BTreeMap, path::Path, process::Command};

use swhy_core::{
    cache::{self, Cache, Lookup},
    model::{Lang, PathStep, SymbolKind},
    parse::{self, Frontend, ParsedFile, ParsedSymbol, Parser, canon, disambiguate, parse_source},
};

/// Blob OID and bytes of every file of `rev`.
fn files_at(repo: &Path, rev: &str) -> Vec<(String, String, Vec<u8>)> {
    let tree = fixtures::git(repo, &["ls-tree", "-r", rev]);
    tree.lines()
        .map(|line| {
            let (meta, path) = line.split_once('\t').unwrap();
            let oid = meta.split_whitespace().nth(2).unwrap().to_string();
            let out = Command::new("git")
                .args(["cat-file", "blob", &oid])
                .current_dir(repo)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_SYSTEM", "/dev/null")
                .output()
                .unwrap();
            assert!(out.status.success());
            (path.to_string(), oid, out.stdout)
        })
        .collect()
}

/// Parses every Swift and ObjC file of `rev` and numbers namesakes over the
/// revision.
fn parse_revision(repo: &Path, rev: &str) -> Vec<ParsedFile> {
    let mut parser = Parser::new();
    let mut files: Vec<ParsedFile> = files_at(repo, rev)
        .into_iter()
        .filter(|(path, _, _)| parse::lang_for_path(path).is_some())
        .map(|(path, _, bytes)| parser.parse(&path, &bytes))
        .collect();
    disambiguate(&mut files);
    files
}

fn by_key(files: &[ParsedFile]) -> BTreeMap<(String, String, bool), ParsedSymbol> {
    let mut map = BTreeMap::new();
    for f in files {
        for s in &f.symbols {
            let k = (s.snapshot.key.0.clone(), f.path.clone(), s.decl_only);
            assert!(
                map.insert(k.clone(), s.clone()).is_none(),
                "duplicate {k:?}"
            );
        }
    }
    map
}

struct Row {
    id: &'static str,
    path: &'static str,
    key: &'static str,
    kind: SymbolKind,
    lines: (u32, u32),
    decl_only: bool,
    in_extension: bool,
    conditional: &'static [&'static str],
}

const fn row(
    id: &'static str,
    path: &'static str,
    key: &'static str,
    kind: SymbolKind,
    lines: (u32, u32),
) -> Row {
    Row {
        id,
        path,
        key,
        kind,
        lines,
        decl_only: false,
        in_extension: false,
        conditional: &[],
    }
}

const VM: &str = "Cards/CardViewModel.swift";
const EXT: &str = "Network/CardViewModel+Network.swift";
const H: &str = "Legacy/CardsController.h";
const M: &str = "Legacy/CardsController.m";
const CAT: &str = "Legacy/CardsController+Network.m";

/// The table of docs/TZ.md «Формат ключа символа» (K1–K12) and the pitfalls
/// of «Подводные камни API» (P*), on `fx-parse` at HEAD.
fn table() -> Vec<Row> {
    use SymbolKind::*;
    vec![
        // K1: `func reloadCards()` in `class CardViewModel`.
        row(
            "K1",
            VM,
            "swift:CardViewModel.reloadCards()",
            Method,
            (12, 18),
        ),
        // K2: `func load(id: String, completion: …)`.
        row(
            "K2",
            VM,
            "swift:CardViewModel.load(id:completion:)",
            Method,
            (20, 22),
        ),
        // K3: `func load(_ id: String)`.
        row("K3", VM, "swift:CardViewModel.load(_:)", Method, (24, 26)),
        // K4: `init(api: API)`.
        row("K4", VM, "swift:CardViewModel.init(api:)", Init, (8, 10)),
        // K5 and pitfall «subscript без имени»: `subscript(index: Int)`.
        row(
            "K5",
            VM,
            "swift:CardViewModel.subscript(index:)",
            Subscript,
            (28, 30),
        ),
        // K6: `var isEmpty: Bool { … }`.
        row("K6", VM, "swift:CardViewModel.isEmpty", Property, (5, 5)),
        // K7 and pitfall «extension в другом файле»: same container.
        Row {
            in_extension: true,
            ..row("K7", EXT, "swift:CardViewModel.refresh()", Method, (2, 4))
        },
        // K8: nested type `CardViewModel.State.reset()`.
        row(
            "K8",
            VM,
            "swift:CardViewModel.State.reset()",
            Method,
            (37, 37),
        ),
        // K9: global function.
        row(
            "K9",
            "Cards/Format.swift",
            "swift:<global>.formatAmount(_:)",
            Function,
            (1, 3),
        ),
        // K10: `- (void)loadCardsWithId:(NSString *)id completion:…`.
        row(
            "K10",
            M,
            "objc:CardsController.-loadCardsWithId:completion:",
            ObjCMethod,
            (5, 12),
        ),
        Row {
            decl_only: true,
            ..row(
                "K10.h",
                H,
                "objc:CardsController.-loadCardsWithId:completion:",
                ObjCMethod,
                (13, 13),
            )
        },
        // K11: `+ (instancetype)sharedInstance`.
        row(
            "K11",
            M,
            "objc:CardsController.+sharedInstance",
            ObjCMethod,
            (14, 17),
        ),
        Row {
            decl_only: true,
            ..row(
                "K11.h",
                H,
                "objc:CardsController.+sharedInstance",
                ObjCMethod,
                (14, 14),
            )
        },
        // K12: method of category `CardsController (Network)`.
        Row {
            in_extension: true,
            ..row(
                "K12",
                CAT,
                "objc:CardsController.-reloadFromNetwork",
                ObjCMethod,
                (5, 7),
            )
        },
        // Pitfall «поле `name`»: the result type `Result<Card, Error>` and the
        // parameter type `Source` also carry the field `name`.
        row(
            "P-name",
            VM,
            "swift:CardViewModel.make(from:)",
            Method,
            (32, 34),
        ),
        // Pitfall «`#if`»: two implementations under different branches.
        Row {
            conditional: &["#if DEBUG"],
            ..row("P-if.1", VM, "swift:CardViewModel.dump()", Method, (41, 41))
        },
        Row {
            conditional: &["#if DEBUG / #else"],
            ..row(
                "P-if.2",
                VM,
                "swift:CardViewModel.dump()#2",
                Method,
                (43, 43),
            )
        },
        // Namesakes of one revision in two modules: «путь файла, затем позиция».
        row(
            "N-1",
            "Cards/Format.swift",
            "swift:<global>.formatAmount(_:)",
            Function,
            (1, 3),
        ),
        row(
            "N-2",
            "Payments/Format.swift",
            "swift:<global>.formatAmount(_:)#2",
            Function,
            (1, 3),
        ),
        // Types by `declaration_kind` (class, struct) and ObjC classes.
        row("T-class", VM, "swift:CardViewModel", Type, (3, 45)),
        row("T-struct", VM, "swift:CardViewModel.State", Type, (36, 38)),
        Row {
            decl_only: true,
            ..row("T-interface", H, "objc:CardsController", Type, (10, 16))
        },
        row("T-implementation", M, "objc:CardsController", Type, (3, 19)),
    ]
}

#[test]
fn key_table() {
    let repo = fixtures::build("fx-parse");
    let files = parse_revision(&repo, "HEAD");
    let symbols = by_key(&files);
    for r in table() {
        let k = (r.key.to_string(), r.path.to_string(), r.decl_only);
        let s = symbols
            .get(&k)
            .unwrap_or_else(|| panic!("{}: no {k:?}; have {:#?}", r.id, symbols.keys()));
        assert_eq!(s.snapshot.kind, r.kind, "{}", r.id);
        assert_eq!(s.snapshot.lines, r.lines, "{}", r.id);
        assert_eq!(s.snapshot.path, r.path, "{}", r.id);
        assert_eq!(s.in_extension, r.in_extension, "{}", r.id);
        assert_eq!(s.conditional, r.conditional, "{}", r.id);
        assert!(!s.degraded, "{}", r.id);
        let lang = if r.key.starts_with("swift:") {
            Lang::Swift
        } else {
            Lang::ObjC
        };
        assert_eq!(s.snapshot.lang, lang, "{}", r.id);
    }
    for f in &files {
        assert!(!f.has_error, "{}", f.path);
        assert!(f.warnings.is_empty(), "{}: {:?}", f.path, f.warnings);
    }
}

#[test]
fn every_symbol_of_the_swift_file_and_nothing_else() {
    let repo = fixtures::build("fx-parse");
    let files = parse_revision(&repo, "HEAD");
    let vm = files.iter().find(|f| f.path == VM).unwrap();
    let keys: Vec<&str> = vm.symbols.iter().map(|s| s.snapshot.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "swift:CardViewModel",
            "swift:CardViewModel.isEmpty",
            "swift:CardViewModel.items",
            "swift:CardViewModel.init(api:)",
            "swift:CardViewModel.reloadCards()",
            "swift:CardViewModel.load(id:completion:)",
            "swift:CardViewModel.load(_:)",
            "swift:CardViewModel.subscript(index:)",
            "swift:CardViewModel.make(from:)",
            "swift:CardViewModel.State",
            "swift:CardViewModel.State.reset()",
            "swift:CardViewModel.dump()",
            "swift:CardViewModel.dump()#2",
        ]
    );
    let h = files.iter().find(|f| f.path == H).unwrap();
    let keys: Vec<&str> = h.symbols.iter().map(|s| s.snapshot.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "objc:CardsController",
            "objc:CardsController.cards",
            "objc:CardsController.-initWithName:",
            "objc:CardsController.-loadCardsWithId:completion:",
            "objc:CardsController.+sharedInstance",
            "objc:CardsController.-reset",
        ]
    );
    assert!(h.symbols.iter().all(|s| s.decl_only));
}

/// «Модуль и файл в ключ не входят: при переезде между модулями ключ не
/// меняется.»
#[test]
fn key_does_not_depend_on_file_or_module() {
    let repo = fixtures::build("fx-parse");
    let before = by_key(&parse_revision(&repo, "HEAD~1"));
    let after = by_key(&parse_revision(&repo, "HEAD"));
    let old = &before[&(
        "swift:CardViewModel.refresh()".to_string(),
        "Cards/CardViewModel+Network.swift".to_string(),
        false,
    )];
    let new = &after[&(
        "swift:CardViewModel.refresh()".to_string(),
        EXT.to_string(),
        false,
    )];
    assert_eq!(old.snapshot.key, new.snapshot.key);
    assert_eq!(old.snapshot.body_hash, new.snapshot.body_hash);
    assert_eq!(old.snapshot.signature_hash, new.snapshot.signature_hash);
    assert_ne!(old.snapshot.path, new.snapshot.path);
}

/// The `#n` suffix: «в порядке «путь файла, затем позиция»», «Суффикс
/// считается в каждой ревизии заново».
#[test]
fn namesake_suffixes_are_counted_per_revision() {
    let a = parse_source("Z/Format.swift", b"func formatAmount(_ a: Int) {}\n");
    let b = parse_source("A/Format.swift", b"func formatAmount(_ a: Int) {}\n");
    // Each file alone: no suffix.
    assert_eq!(
        a.symbols[0].snapshot.key.0,
        "swift:<global>.formatAmount(_:)"
    );
    assert_eq!(
        b.symbols[0].snapshot.key.0,
        "swift:<global>.formatAmount(_:)"
    );
    // Together: the path decides, not the order of the slice.
    let mut rev = vec![a.clone(), b.clone()];
    disambiguate(&mut rev);
    assert_eq!(
        rev[0].symbols[0].snapshot.key.0,
        "swift:<global>.formatAmount(_:)#2"
    );
    assert_eq!(
        rev[1].symbols[0].snapshot.key.0,
        "swift:<global>.formatAmount(_:)"
    );
    // Anchors follow the key.
    let mut with_body = vec![
        parse_source("B.swift", b"func f() { g() }\n"),
        parse_source("A.swift", b"func f() { h() }\n"),
    ];
    disambiguate(&mut with_body);
    assert_eq!(
        with_body[0].symbols[0].anchors[0].anchor.symbol.0,
        "swift:<global>.f()#2"
    );
    // Again on the same files: the same keys.
    let mut again = rev.clone();
    disambiguate(&mut again);
    assert_eq!(again, rev);
    // A later revision without the other file: the suffix disappears.
    let mut later = vec![a];
    disambiguate(&mut later);
    assert_eq!(
        later[0].symbols[0].snapshot.key.0,
        "swift:<global>.formatAmount(_:)"
    );
}

/// tree-sitter-swift node kinds of «Подводные камни API»: every kind of
/// `class_declaration` by `declaration_kind`, protocols and their members,
/// `deinit`, properties with several bindings, closures are not symbols.
#[test]
fn every_swift_declaration_kind() {
    let src = br#"
class C { deinit {} }
struct S { var a = 1, b: Int = 2; let (x, y) = (1, 2) }
enum E { case one
    func f() {} }
actor A { func run() async {} }
extension S.Inner<Int>: P where T == Int { func g() {} }
protocol P {
    associatedtype T
    func req(a: Int) -> Int
    var value: Int { get set }
    init(x: Int)
    subscript(i: Int) -> Int { get }
}
let global = 1
func top() { let closure = { (x: Int) in x } }
"#;
    let f = parse_source("K.swift", src);
    assert!(!f.has_error, "{:?}", f.warnings);
    let got: Vec<(String, SymbolKind, bool)> = f
        .symbols
        .iter()
        .map(|s| (s.snapshot.key.0.clone(), s.snapshot.kind, s.decl_only))
        .collect();
    use SymbolKind::*;
    let want: Vec<(String, SymbolKind, bool)> = [
        ("swift:C", Type, false),
        ("swift:C.deinit", Deinit, false),
        ("swift:S", Type, false),
        ("swift:S.a", Property, false),
        ("swift:S.b", Property, false),
        ("swift:E", Type, false),
        ("swift:E.f()", Method, false),
        ("swift:A", Type, false),
        ("swift:A.run()", Method, false),
        ("swift:S.Inner.g()", Method, false),
        ("swift:P", Type, false),
        // «Протокольные требования — отдельные символы вида `Type`».
        ("swift:P.T", Type, true),
        ("swift:P.req(a:)", Type, true),
        ("swift:P.value", Type, true),
        ("swift:P.init(x:)", Type, true),
        ("swift:P.subscript(i:)", Type, true),
        ("swift:<global>.global", Property, false),
        ("swift:<global>.top()", Function, false),
    ]
    .into_iter()
    .map(|(k, kind, d)| (k.to_string(), kind, d))
    .collect();
    assert_eq!(got, want);
    let ext = f
        .symbols
        .iter()
        .find(|s| s.base_key == "swift:S.Inner.g()")
        .unwrap();
    assert!(ext.in_extension);
}

/// Pitfall «поле `name` ловушка» in isolation: the name, not a type.
#[test]
fn name_field_on_result_and_parameter_types() {
    let f = parse_source(
        "N.swift",
        b"struct Bar {}\nstruct Foo {}\nfunc make(x: Foo, _ y: Bar) -> Bar { Bar() }\n",
    );
    let keys: Vec<&str> = f.symbols.iter().map(|s| s.snapshot.key.as_str()).collect();
    assert_eq!(
        keys,
        vec!["swift:Bar", "swift:Foo", "swift:<global>.make(x:_:)"]
    );
}

/// `#if`: nested branches, `#elseif`, a symbol after `#endif` has no mark.
#[test]
fn conditional_compilation_marks() {
    let src = b"class C {
#if os(iOS)
    func a() {}
  #if   DEBUG
    func b() {}
  #endif
#elseif os(macOS)
    func a() {}
#else
    func a() {}
#endif
    func c() {}
}
";
    let f = parse_source("C.swift", src);
    let got: Vec<(&str, Vec<&str>)> = f
        .symbols
        .iter()
        .map(|s| {
            (
                s.snapshot.key.as_str(),
                s.conditional.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            ("swift:C", vec![]),
            ("swift:C.a()", vec!["#if os(iOS)"]),
            ("swift:C.b()", vec!["#if os(iOS)", "#if DEBUG"]),
            ("swift:C.a()#2", vec!["#if os(iOS) / #elseif os(macOS)"]),
            ("swift:C.a()#3", vec!["#if os(iOS) / #else"]),
            ("swift:C.c()", vec![]),
        ]
    );
}

/// «Символ с `node.has_error()` — признак `degraded`». The three known
/// failures of «Подводные камни API»: `#if` between `case`s, `#if` around one
/// attribute, a `do` expression.
#[test]
fn degraded_symbols_and_their_neighbours() {
    let src = b"struct Failures {
    func before() {}
    func switchWithIf(_ m: Mode) -> Int {
        switch m {
        case .a: return 1
        #if DEBUG
        case .b: return 2
        #endif
        default: return 0
        }
    }
    func between() {}
    #if os(iOS)
    @available(iOS 17, *)
    #endif
    func attributeWithIf() {}
    func doExpression() throws -> Int {
        let x = do { try load() } catch { 0 }
        return x
    }
    func after() {}
}
";
    let f = parse_source("F.swift", src);
    assert!(f.has_error && f.tree_sitter_error);
    assert_eq!(f.frontend, Frontend::TreeSitter);
    assert!(f.warnings.iter().any(|w| w.starts_with("parse_error")));
    let degraded: BTreeMap<&str, bool> = f
        .symbols
        .iter()
        .map(|s| (s.snapshot.key.as_str(), s.degraded))
        .collect();
    assert_eq!(
        degraded,
        BTreeMap::from([
            ("swift:Failures", true),
            ("swift:Failures.before()", false),
            // tree-sitter-swift 0.7.4 keeps `#if` between cases as directives
            // inside the case statements, without an ERROR node.
            ("swift:Failures.switchWithIf(_:)", false),
            ("swift:Failures.between()", false),
            // The ERROR node of the attribute is a sibling right before the
            // declaration (docs/decisions.md ADR-16).
            ("swift:Failures.attributeWithIf()", true),
            ("swift:Failures.doExpression()", true),
            ("swift:Failures.after()", false),
        ])
    );
    let switch = f
        .symbols
        .iter()
        .find(|s| s.base_key == "swift:Failures.switchWithIf(_:)")
        .unwrap();
    let cases: Vec<(Vec<PathStep>, &str)> = switch
        .anchors
        .iter()
        .map(|a| (a.anchor.tree_path.clone(), a.anchor.raw_text.as_str()))
        .filter(|(p, _)| p.len() == 4)
        .collect();
    use PathStep::*;
    assert_eq!(
        cases,
        vec![
            (vec![Body, Stmt(0), Case(0), Stmt(0)], "return 1"),
            (vec![Body, Stmt(0), Case(1), Stmt(0)], "return 2"),
            (vec![Body, Stmt(0), Case(2), Stmt(0)], "return 0"),
        ]
    );
}

/// A broken file does not stop the parse (C8 of the checklist).
#[test]
fn garbage_does_not_panic() {
    for src in [
        &b"}}}} func ((( class {"[..],
        b"\xff\xfe\x00 invalid utf8 func f() {}",
        b"",
        b"@interface X : \n- (void)",
    ] {
        let _ = parse_source("G.swift", src);
        let _ = parse_source("G.m", src);
    }
}

#[test]
fn hashes_ignore_whitespace_and_comments_until_e6() {
    let base = parse_source(
        "H.swift",
        b"class H {\n    @discardableResult\n    func f(a: Int) -> Int {\n        return a + 1\n    }\n}\n",
    );
    let spaced = parse_source(
        "H.swift",
        b"class H {\n  @discardableResult func f( a : Int )->Int { // why\n return a+1 /* sum */ }\n}\n",
    );
    let body = parse_source(
        "H.swift",
        b"class H {\n    @discardableResult\n    func f(a: Int) -> Int {\n        return a + 2\n    }\n}\n",
    );
    let attr = parse_source(
        "H.swift",
        b"class H {\n    @MainActor\n    func f(a: Int) -> Int {\n        return a + 1\n    }\n}\n",
    );
    let f = |p: &ParsedFile| p.symbols[1].snapshot.clone();
    assert_eq!(f(&base).key.0, "swift:H.f(a:)");
    assert_eq!(f(&base).body_hash, f(&spaced).body_hash);
    assert_eq!(f(&base).signature_hash, f(&spaced).signature_hash);
    assert_ne!(f(&base).body_hash, f(&body).body_hash);
    assert_eq!(f(&base).signature_hash, f(&body).signature_hash);
    assert_eq!(f(&base).body_hash, f(&attr).body_hash);
    assert_ne!(f(&base).signature_hash, f(&attr).signature_hash);
    // The hashes are blake3 of the normalised text.
    let s = &base.symbols[1];
    assert_eq!(
        s.signature_text,
        "@discardableResult func f ( a : Int ) -> Int"
    );
    assert_eq!(s.body_text, "{ return a + 1 }");
    assert_eq!(
        s.snapshot.body_hash,
        *blake3::hash(b"{ return a + 1 }").as_bytes()
    );
    assert_eq!(
        s.snapshot.signature_hash,
        canon::hash("@discardableResult func f ( a : Int ) -> Int")
    );
}

/// Anchors: path in the tree + hash of the statement (E2, step 5).
#[test]
fn statement_anchors() {
    use PathStep::*;
    let repo = fixtures::build("fx-parse");
    let files = parse_revision(&repo, "HEAD");
    let symbols = by_key(&files);
    let anchors = |key: &str, path: &str| -> Vec<(Vec<PathStep>, (u32, u32), String)> {
        symbols[&(key.to_string(), path.to_string(), false)]
            .anchors
            .iter()
            .map(|a| {
                (
                    a.anchor.tree_path.clone(),
                    a.lines,
                    a.anchor.raw_text.clone(),
                )
            })
            .collect()
    };
    assert_eq!(
        anchors("swift:CardViewModel.reloadCards()", VM),
        vec![
            (
                vec![Body, Stmt(0)],
                (13, 13),
                "guard !isLoading else { return }".into()
            ),
            (
                vec![Body, Stmt(0), GuardElse, Stmt(0)],
                (13, 13),
                "return".into()
            ),
            (vec![Body, Stmt(1)], (14, 14), "items.removeAll()".into()),
            (
                vec![Body, Stmt(2)],
                (15, 17),
                "load(id: \"all\") { [weak self] result in".into()
            ),
            (
                vec![Body, Stmt(2), Closure(0), Stmt(0)],
                (16, 16),
                "self?.apply(result)".into()
            ),
        ]
    );
    assert_eq!(
        anchors("objc:CardsController.-loadCardsWithId:completion:", M),
        vec![
            (vec![Body, Stmt(0)], (6, 8), "if (id == nil) {".into()),
            (
                vec![Body, Stmt(0), IfThen, Stmt(0)],
                (7, 7),
                "return;".into()
            ),
            (
                vec![Body, Stmt(1)],
                (9, 11),
                "[self.api fetch:id done:^(NSArray *result) {".into()
            ),
            (
                vec![Body, Stmt(1), Closure(0), Stmt(0)],
                (10, 10),
                "completion(result);".into()
            ),
        ]
    );
    let s = &symbols[&(
        "swift:CardViewModel.reloadCards()".to_string(),
        VM.to_string(),
        false,
    )];
    assert_eq!(
        s.anchors[2].anchor.canon_hash,
        canon::hash("items . removeAll ( )")
    );
    assert!(s.anchors.iter().all(|a| a.anchor.symbol == s.snapshot.key));
}

#[test]
fn statement_paths_of_every_compound_statement() {
    use PathStep::*;
    let src = b"func f() {
    if a { b() } else if c { d() } else { e() }
    for i in xs { g(i) }
    while w { h() }
    repeat { r() } while z
    switch k { case 1: one() default: two() }
    do { try t() } catch E.x { c1() } catch { c2() }
    defer { done() }
    func local() { l() }
    var v: Int { get { 1 } set { s() } }
}
";
    let f = parse_source("S.swift", src);
    let paths: Vec<Vec<PathStep>> = f.symbols[0]
        .anchors
        .iter()
        .map(|a| a.anchor.tree_path.clone())
        .collect();
    for want in [
        vec![Body, Stmt(0), IfThen, Stmt(0)],
        vec![Body, Stmt(0), IfElse, Stmt(0), IfThen, Stmt(0)],
        vec![Body, Stmt(0), IfElse, Stmt(0), IfElse, Stmt(0)],
        vec![Body, Stmt(1), LoopBody, Stmt(0)],
        vec![Body, Stmt(2), LoopBody, Stmt(0)],
        vec![Body, Stmt(3), LoopBody, Stmt(0)],
        vec![Body, Stmt(4), Case(0), Stmt(0)],
        vec![Body, Stmt(4), Case(1), Stmt(0)],
        vec![Body, Stmt(5), DoBody, Stmt(0)],
        vec![Body, Stmt(5), Catch(0), Stmt(0)],
        vec![Body, Stmt(5), Catch(1), Stmt(0)],
        vec![Body, Stmt(6), DeferBody, Stmt(0)],
        vec![Body, Stmt(7), Body, Stmt(0)],
    ] {
        assert!(paths.contains(&want), "{want:?} not in {paths:#?}");
    }
    let prop = parse_source("P.swift", b"var v: Int { get { 1 } set { s() } }\n");
    let paths: Vec<Vec<PathStep>> = prop.symbols[0]
        .anchors
        .iter()
        .map(|a| a.anchor.tree_path.clone())
        .collect();
    assert_eq!(
        paths,
        vec![
            vec![Body, Accessor(0), Stmt(0)],
            vec![Body, Accessor(1), Stmt(0)]
        ]
    );
}

#[test]
fn objc_statement_paths() {
    use PathStep::*;
    let src = b"@implementation C
- (void)m {
    @try { a(); } @catch (NSException *e) { b(); } @finally { c(); }
    switch (x) { case 1: d(); break; default: e(); }
    if (y) z(); else if (w) q();
#if DEBUG
    dbg();
#endif
    while (k) { l(); }
    @synchronized (self) { s(); }
}
@end
";
    let f = parse_source("C.m", src);
    let m = f
        .symbols
        .iter()
        .find(|s| s.base_key == "objc:C.-m")
        .unwrap();
    let got: Vec<(Vec<PathStep>, &str)> = m
        .anchors
        .iter()
        .map(|a| (a.anchor.tree_path.clone(), a.anchor.raw_text.as_str()))
        .collect();
    let want: Vec<(Vec<PathStep>, &str)> = vec![
        (
            vec![Body, Stmt(0)],
            "@try { a(); } @catch (NSException *e) { b(); } @finally { c(); }",
        ),
        (vec![Body, Stmt(0), DoBody, Stmt(0)], "a();"),
        (vec![Body, Stmt(0), Catch(0), Stmt(0)], "b();"),
        (vec![Body, Stmt(0), Finally, Stmt(0)], "c();"),
        (
            vec![Body, Stmt(1)],
            "switch (x) { case 1: d(); break; default: e(); }",
        ),
        (vec![Body, Stmt(1), Case(0), Stmt(0)], "d();"),
        (vec![Body, Stmt(1), Case(0), Stmt(1)], "break;"),
        (vec![Body, Stmt(1), Case(1), Stmt(0)], "e();"),
        (vec![Body, Stmt(2)], "if (y) z(); else if (w) q();"),
        (vec![Body, Stmt(2), IfThen, Stmt(0)], "z();"),
        (vec![Body, Stmt(2), IfElse, Stmt(0)], "if (w) q();"),
        (
            vec![Body, Stmt(2), IfElse, Stmt(0), IfThen, Stmt(0)],
            "q();",
        ),
        // `#if` inside a body is flattened, as the flat Swift directives.
        (vec![Body, Stmt(3)], "dbg();"),
        (vec![Body, Stmt(4)], "while (k) { l(); }"),
        (vec![Body, Stmt(4), LoopBody, Stmt(0)], "l();"),
        (vec![Body, Stmt(5)], "@synchronized (self) { s(); }"),
        (vec![Body, Stmt(5), Nested, Stmt(0)], "s();"),
    ];
    assert_eq!(got, want);
}

/// «tree-sitter-objc: предобработка обязательна»: without the pre-pass the
/// header of `fx-parse` does not parse; with it, it does, and the offsets are
/// those of the original file.
#[test]
fn objc_prepass_is_required_and_keeps_offsets() {
    let repo = fixtures::build("fx-parse");
    let header = std::fs::read(repo.join(H)).unwrap();
    let mut ts = tree_sitter::Parser::new();
    let lang: tree_sitter::Language = tree_sitter_objc::LANGUAGE.into();
    ts.set_language(&lang).unwrap();
    let (_, raw_error) = parse::objc::parse(&mut ts, &header);
    assert!(raw_error, "the header parses without the pre-pass");
    let prepared = parse::objc_prepass::prepass(&header);
    assert_eq!(prepared.len(), header.len());
    let (raw, error) = parse::objc::parse(&mut ts, &prepared);
    assert!(!error);
    let names: Vec<&str> = raw.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "CardsController",
            "cards",
            "-initWithName:",
            "-loadCardsWithId:completion:",
            "+sharedInstance",
            "-reset"
        ]
    );
    // The byte range points at the same text in the original file.
    let init = &raw[2];
    let text = std::str::from_utf8(&header[init.range.clone()]).unwrap();
    assert_eq!(
        text,
        "- (instancetype)initWithName:(NSString *)name NS_DESIGNATED_INITIALIZER;"
    );
}

/// «Селектор — склейка `кусок:` для каждого `identifier`, за которым идёт
/// параметр; для метода без аргументов — одиночный `identifier`».
#[test]
fn objc_selectors() {
    let src = b"@interface K : NSObject
- (void)reload;
- (void)setValue:(id)value forKey:(NSString *)key;
+ (instancetype)cardWithColor:(UIColor *)color;
- (BOOL)saveAndReturnError:(NSError **)error;
@end
@protocol KDelegate
@optional
- (void)k:(K *)k didFinish:(BOOL)ok;
@end
@interface K ()
- (void)privateThing;
@end
";
    let f = parse_source("K.h", src);
    let keys: Vec<(&str, bool)> = f
        .symbols
        .iter()
        .map(|s| (s.snapshot.key.as_str(), s.in_extension))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("objc:K", false),
            ("objc:K.-reload", false),
            ("objc:K.-setValue:forKey:", false),
            ("objc:K.+cardWithColor:", false),
            ("objc:K.-saveAndReturnError:", false),
            ("objc:KDelegate", false),
            ("objc:KDelegate.-k:didFinish:", false),
            // Class extension: like a category, not part of the key.
            ("objc:K.-privateThing", true),
        ]
    );
    let save = &f.symbols[4];
    // `NSError **` is not counted (docs/TZ.md, E9, step 4: «число параметров
    // без error- и completion-параметра»).
    assert_eq!(save.snapshot.skeleton.param_count, 0);
}

#[test]
fn objc_conditional_members_and_c_functions() {
    let src = b"@implementation K
#if DEBUG
- (void)dump { }
#else
- (void)dump { x(); }
#endif
@end
static void helper(int a, char *b) { }
";
    let f = parse_source("K.m", src);
    let got: Vec<(&str, Vec<&str>)> = f
        .symbols
        .iter()
        .map(|s| {
            (
                s.snapshot.key.as_str(),
                s.conditional.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            ("objc:K", vec![]),
            ("objc:K.-dump", vec!["#if DEBUG"]),
            ("objc:K.-dump#2", vec!["#if DEBUG / #else"]),
            ("objc:<global>.helper(_:_:)", vec![]),
        ]
    );
}

#[test]
fn skeleton_of_a_fixture_method() {
    let repo = fixtures::build("fx-parse");
    let symbols = by_key(&parse_revision(&repo, "HEAD"));
    let s = &symbols[&(
        "swift:CardViewModel.reloadCards()".to_string(),
        VM.to_string(),
        false,
    )];
    let sk = &s.snapshot.skeleton;
    let selectors: Vec<&str> = sk.selectors.iter().map(String::as_str).collect();
    assert_eq!(selectors, vec!["apply(_:)", "load(id:)", "removeAll()"]);
    let literals: Vec<&str> = sk.string_literals.iter().map(String::as_str).collect();
    assert_eq!(literals, vec!["all"]);
    assert_eq!(sk.param_count, 0);
    assert_eq!(sk.control.returns, 1);
    let load = &symbols[&(
        "swift:CardViewModel.load(id:completion:)".to_string(),
        VM.to_string(),
        false,
    )];
    // The completion parameter is not counted.
    assert_eq!(load.snapshot.skeleton.param_count, 1);
}

/// «Детерминизм: одинаковый вход даёт побайтово одинаковый JSON».
#[test]
fn the_same_blob_gives_the_same_bytes() {
    let repo = fixtures::build("fx-parse");
    let src = std::fs::read(repo.join(VM)).unwrap();
    let a = serde_json::to_string(&parse_source(VM, &src)).unwrap();
    let b = serde_json::to_string(&Parser::new().parse(VM, &src)).unwrap();
    assert_eq!(a, b);
}

/// «Результат разбора блоба — в кеш `parse` по OID»; the cache lives in
/// `<git-common-dir>/swhy/cache.sqlite`.
#[test]
fn parse_cache_by_blob_oid() {
    let scratch = fixtures::root()
        .join(".fresh")
        .join(format!("e2-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    fixtures::build_fresh("fx-parse", &scratch);
    let common = fixtures::git(
        &scratch,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    );
    let common = Path::new(common.trim());
    let cache = Cache::for_git_common_dir(common).unwrap();
    assert!(common.join("swhy").join("cache.sqlite").is_file());
    assert_eq!(cache::cache_path(common), common.join("swhy/cache.sqlite"));
    // The repository does not see the cache.
    assert_eq!(fixtures::git(&scratch, &["status", "--porcelain"]), "");

    let old = files_at(&scratch, "HEAD~1");
    let new = files_at(&scratch, "HEAD");
    let (_, oid_old, bytes) = old
        .iter()
        .find(|(p, _, _)| p == "Cards/CardViewModel+Network.swift")
        .unwrap()
        .clone();
    let (_, oid_new, _) = new.iter().find(|(p, _, _)| p == EXT).unwrap().clone();
    assert_eq!(oid_old, oid_new, "the move keeps the blob");

    let mut parser = Parser::new();
    let (first, l1) = cache::parse_blob(
        &mut parser,
        &cache,
        &oid_old,
        "Cards/CardViewModel+Network.swift",
        &bytes,
    );
    assert_eq!(l1, Lookup::Miss);
    assert_eq!(cache.parse_rows().unwrap(), 1);
    // Same OID at another path: a hit, with the new path.
    let (second, l2) = cache::parse_blob(&mut parser, &cache, &oid_new, EXT, &bytes);
    assert_eq!(l2, Lookup::Hit);
    assert_eq!(second.path, EXT);
    assert_eq!(second.symbols[0].snapshot.path, EXT);
    let mut moved = first.clone();
    moved.set_path(EXT);
    assert_eq!(second, moved);
    assert_eq!(second, parser.parse(EXT, &bytes));
    // A parser with the SwiftSyntax helper has its own rows.
    let mut with_helper = Parser::with_fallback("/nonexistent/swhy-swiftsyntax".into());
    let (_, l3) = cache::parse_blob(&mut with_helper, &cache, &oid_new, EXT, &bytes);
    assert_eq!(l3, Lookup::Miss);
    assert_eq!(cache.parse_rows().unwrap(), 2);
    // Reopening the file keeps the rows.
    drop(cache);
    let reopened = Cache::for_git_common_dir(common).unwrap();
    assert_eq!(
        reopened
            .get_parse(&oid_new, Lang::Swift, false)
            .unwrap()
            .map(|mut f| {
                f.set_path(EXT);
                f
            }),
        Some(second)
    );
    assert_eq!(
        reopened.get_parse("0000", Lang::Swift, false).unwrap(),
        None
    );
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn the_parse_table_is_keyed_by_parser_version() {
    let cache = Cache::in_memory().unwrap();
    let file = parse_source("A.swift", b"func a() {}\n");
    cache.put_parse("abc", false, &file).unwrap();
    assert_eq!(
        cache.get_parse("abc", Lang::Swift, false).unwrap(),
        Some(file)
    );
    assert_eq!(cache.get_parse("abc", Lang::ObjC, false).unwrap(), None);
    assert_eq!(parse::PARSER_VERSION, 1);
}

// ---------------------------------------------------------------------------
// SwiftSyntax fallback (docs/decisions.md ADR-15). The helper's JSON for
// tests/data/preview.swift was recorded with
// `tools/swhy-swiftsyntax/.build/release/swhy-swiftsyntax < preview.swift`;
// a shell script replays it, so the test needs no Swift toolchain.

fn data(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// A fake helper: a shell script that prints `json` (or fails).
fn fake_helper(tag: &str, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = fixtures::root().join(".fresh");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("helper-{tag}-{}.sh", std::process::id()));
    std::fs::write(&path, format!("#!/bin/sh\ncat > /dev/null\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn files_with_errors_go_through_the_helper() {
    let src = std::fs::read(data("preview.swift")).unwrap();
    let json = data("preview.swiftsyntax.json");
    let helper = fake_helper("replay", &format!("cat '{}'", json.display()));

    // tree-sitter alone: an error, degraded symbols, `init`-less view.
    let ts = parse_source("CardView.swift", &src);
    assert!(ts.tree_sitter_error && ts.has_error);
    assert!(ts.symbols.iter().any(|s| s.degraded));

    let f = Parser::with_fallback(helper.clone()).parse("CardView.swift", &src);
    assert_eq!(f.frontend, Frontend::SwiftSyntax);
    assert!(f.tree_sitter_error);
    assert!(!f.has_error);
    assert!(f.warnings.is_empty(), "{:?}", f.warnings);
    let keys: Vec<(&str, SymbolKind, (u32, u32), bool)> = f
        .symbols
        .iter()
        .map(|s| {
            (
                s.snapshot.key.as_str(),
                s.snapshot.kind,
                s.snapshot.lines,
                s.degraded,
            )
        })
        .collect();
    use SymbolKind::*;
    assert_eq!(
        keys,
        vec![
            ("swift:CardView", Type, (3, 17), false),
            ("swift:CardView.title", Property, (4, 4), false),
            ("swift:CardView.body", Property, (6, 8), false),
            ("swift:CardView.shared()", Method, (10, 16), false),
        ]
    );
    // Hashes and anchors are computed by the same code as for tree-sitter:
    // on a symbol both parsers read correctly they agree.
    let title_ts = &ts.symbols[1];
    let title_fb = &f.symbols[1];
    assert_eq!(title_ts.snapshot, title_fb.snapshot);
    let body_ts = &ts.symbols[2];
    let body_fb = &f.symbols[2];
    assert_eq!(body_ts.snapshot, body_fb.snapshot);
    assert_eq!(body_ts.anchors, body_fb.anchors);
    let shared: Vec<Vec<PathStep>> = f.symbols[3]
        .anchors
        .iter()
        .map(|a| a.anchor.tree_path.clone())
        .collect();
    use PathStep::*;
    assert_eq!(
        shared,
        vec![
            vec![Body, Stmt(0)],
            vec![Body, Stmt(0), DoBody, Stmt(0)],
            vec![Body, Stmt(0), Catch(0), Stmt(0)],
        ]
    );
    let _ = std::fs::remove_file(helper);
}

#[test]
fn clean_files_do_not_call_the_helper_and_a_failing_helper_is_a_warning() {
    let failing = fake_helper("fail", "echo boom >&2; exit 1");
    let mut parser = Parser::with_fallback(failing.clone());
    let clean = parser.parse("A.swift", b"func a() {}\n");
    assert_eq!(clean.frontend, Frontend::TreeSitter);
    assert!(clean.warnings.is_empty(), "{:?}", clean.warnings);

    let src = std::fs::read(data("preview.swift")).unwrap();
    let broken = parser.parse("CardView.swift", &src);
    assert_eq!(broken.frontend, Frontend::TreeSitter);
    assert!(broken.has_error);
    assert!(
        broken
            .warnings
            .iter()
            .any(|w| w.starts_with("swiftsyntax_failed") && w.contains("boom")),
        "{:?}",
        broken.warnings
    );
    assert_eq!(broken.symbols, parse_source("CardView.swift", &src).symbols);
    let _ = std::fs::remove_file(failing);
}

/// Places where tree-sitter-swift 0.7.4 splits or loses a statement without
/// reporting an error; the front-end restores what Swift reads (and what the
/// SwiftSyntax helper reports, docs/decisions.md ADR-15).
#[test]
fn statements_tree_sitter_splits_or_drops() {
    use PathStep::*;
    let src = b"func f() -> Bool {
    outer: for x in xs {
        switch x {
        case 1:
            a()
            fallthrough
        case 2:
            break outer
        default:
            break
        }
    }
    final class Local {
        init() { run { inside() } }
    }
    if k {
#if DEBUG
        return
#endif
    }
    return
        a && b
}
";
    let f = parse_source("T.swift", src);
    assert!(!f.has_error, "{:?}", f.warnings);
    let got: Vec<(Vec<PathStep>, &str)> = f.symbols[0]
        .anchors
        .iter()
        .map(|a| (a.anchor.tree_path.clone(), a.anchor.raw_text.as_str()))
        .collect();
    let want: Vec<(Vec<PathStep>, &str)> = vec![
        // The label belongs to the loop.
        (vec![Body, Stmt(0)], "outer: for x in xs {"),
        (vec![Body, Stmt(0), LoopBody, Stmt(0)], "switch x {"),
        (
            vec![Body, Stmt(0), LoopBody, Stmt(0), Case(0), Stmt(0)],
            "a()",
        ),
        // `fallthrough` is a statement of the case.
        (
            vec![Body, Stmt(0), LoopBody, Stmt(0), Case(0), Stmt(1)],
            "fallthrough",
        ),
        (
            vec![Body, Stmt(0), LoopBody, Stmt(0), Case(1), Stmt(0)],
            "break outer",
        ),
        (
            vec![Body, Stmt(0), LoopBody, Stmt(0), Case(2), Stmt(0)],
            "break",
        ),
        // A local type is one statement; closures of its members are not
        // closures of the function.
        (
            vec![Body, Stmt(1)],
            "final class Local {\n        init() { run { inside() } }\n    }",
        ),
        (vec![Body, Stmt(2)], "if k {"),
        // `#endif` after `return` is not part of the statement.
        (vec![Body, Stmt(2), IfThen, Stmt(0)], "return"),
        // `return` and the expression on the next line are one statement.
        (vec![Body, Stmt(3)], "return\n        a && b"),
    ];
    assert_eq!(got, want);
}
