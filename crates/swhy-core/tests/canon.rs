use swhy_core::{classify::classify_swift, model::ChangeClass::*, parse::canon::swift};

#[test]
fn canonical_equivalences() {
    for (a, b) in [
        ("self.items.count", "items.count"),
        (
            "if let card = card { use(card) }",
            "if let card { use(card) }",
        ),
        ("if (a > b) { f() }", "if a > b { f() }"),
        ("foo(x, completion: { f() })", "foo(x) { f() }"),
        ("items.map() { $0 }", "items.map { $0 }"),
        ("{ return x * 2 }", "{ x * 2 }"),
        ("[a, b,]", "[a,b]"),
        ("let a = 1;", "let a = 1"),
        (
            "struct T { func f() {}\n var n: Int }",
            "struct T { var n: Int\nfunc f() {} }",
        ),
        ("import B\nimport A", "import A\nimport B"),
    ] {
        assert_eq!(swift(a), swift(b), "{a}");
    }
    for (a, b) in [
        ("if let x = y {}", "if let x {}"),
        ("func f() { return x; g() }", "func f() { x; g() }"),
        ("let s = \"a b\"", "let s = \"ab\""),
        (
            "struct T { func f() { a() } }",
            "struct T { func f() { b() } }",
        ),
    ] {
        assert_ne!(swift(a), swift(b), "{a}");
    }
}
#[test]
fn four_classes() {
    for (a, b, expected) in [
        ("func f() { a() }", "func f(){/*x*/a()}", FormatOnly),
        (
            "func f(_ x:Int){ let y=x; p(y) }",
            "func g(_ a:Int){ let b=a; p(b) }",
            RenameOnly,
        ),
        (
            "func f(){ let x=1; p(x) }",
            "func f(){ let y=1; p(x) }",
            Semantic,
        ),
        (
            "func f(){ let x=1; p(o.x) }",
            "func f(){ let y=1; p(o.y) }",
            Semantic,
        ),
        (
            "func f(){ if let x { p(x) } }",
            "func f(){ guard let x else { return }; p(x) }",
            Refactoring,
        ),
        (
            "func f(){ if let x { p(x) } }",
            "func f(){ guard let x else { return }; q(x) }",
            Semantic,
        ),
        (
            "func f(){ use(a + b) }",
            "func f(){ let t = a + b; use(t) }",
            Refactoring,
        ),
        (
            "func f(){ use(a + b,a + b) }",
            "func f(){ let t = a + b; use(t,t) }",
            Semantic,
        ),
        ("func f(){ p() }", "func f(){ q() }", Semantic),
    ] {
        assert_eq!(classify_swift(a, b).class, expected, "{b}");
    }
}
#[test]
fn concurrency_is_never_technical() {
    for (a, b) in [
        ("func f() {}", "@MainActor func f() {}"),
        ("class T {}", "class T: Sendable {}"),
        ("func f() {}", "nonisolated func f() {}"),
        ("func f() {}", "func f() async {}"),
    ] {
        let c = classify_swift(a, b);
        assert_eq!(c.class, Semantic);
        assert!(c.concurrency);
    }
}

#[test]
fn recursive_symbol_and_nonadjacent_single_use() {
    assert_eq!(
        classify_swift("func f() { f() }", "func g() { g() }").class,
        RenameOnly
    );
    assert_eq!(
        classify_swift(
            "func f() { log(); use(a + b) }",
            "func f() { let t = a + b; log(); use(t) }"
        )
        .class,
        Refactoring
    );
}

#[test]
fn extension_move_and_concurrency_survive_tracking() {
    use swhy_core::{
        classify::symbols, git::repo::Repo, model::SymbolKey, parse::parse_source,
        track::symbol::history,
    };
    let old = parse_source("A.swift", b"class C { func f() {} }");
    let new = parse_source("B.swift", b"extension C { func f() {} }");
    assert_eq!(symbols(&old.symbols[1], &new.symbols[0]).class, Refactoring);
    let repo = Repo::open(&fixtures::build("fx-canon")).unwrap();
    let h = history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "B.swift",
        &SymbolKey("swift:<global>.g()".into()),
        None,
        Default::default(),
    )
    .unwrap();
    let actor = h.events.iter().find(|e| e.date == "2024-01-04").unwrap();
    assert!(actor.classification.concurrency);
    assert_eq!(actor.classification.class, Semantic);
}
