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

#[test]
fn comment_does_not_make_an_unused_parameter_live() {
    let a = "func f(_ unused: Int) {}";
    let b = "func f(_ unused: Int) { /* unused */ }";
    assert_eq!(swift(a), swift(b));
    assert_eq!(classify_swift(a, b).class, FormatOnly);
    assert_ne!(
        swift("func f(_ unused: Int) { print(unused) }"),
        swift("func f(_ _: Int) { print(unused) }")
    );
}

#[test]
fn members_and_imports_are_sorted_within_their_compilation_branch() {
    let a = "struct T {\nfunc a() {}\nfunc b() {}\n#if DEBUG\nfunc c() {}\n#endif\n}";
    let b = "struct T {\nfunc b() {}\nfunc a() {}\n#if DEBUG\nfunc c() {}\n#endif\n}";
    let c = "struct T {\nfunc c() {}\nfunc b() {}\n#if DEBUG\nfunc a() {}\n#endif\n}";
    let d = "struct T {\nfunc b() {}\n#if DEBUG\nfunc c() {}\n#endif\nfunc a() {}\n}";
    assert_eq!(swift(a), swift(b));
    assert_eq!(swift(a), swift(d));
    assert_ne!(swift(a), swift(c));
    assert_eq!(
        swift("import B\nstruct T {}\nimport A"),
        swift("import A\nstruct T {}\nimport B")
    );
    assert_ne!(
        swift("import B\n#if X\nimport A\n#endif"),
        swift("import A\n#if X\nimport B\n#endif")
    );
}

#[test]
fn structural_equivalence_is_not_trivia() {
    for (a, b) in [
        ("self.items", "items"),
        ("if (x) {}", "if x {}"),
        ("let a = 1;", "let a = 1"),
        ("func f(){ return 1 }", "func f(){ 1 }"),
    ] {
        assert_eq!(swift(a), swift(b));
        assert_eq!(classify_swift(a, b).class, Refactoring);
    }
}

#[test]
fn alpha_respects_loop_conditional_and_guard_scopes() {
    for (a, b) in [
        (
            "for item in items { print(item) }",
            "for value in items { print(value) }",
        ),
        (
            "for (x,y) in items where x > 0 { print(x,y) }",
            "for (a,b) in items where a > 0 { print(a,b) }",
        ),
        (
            "if let x = source { print(x) }",
            "if let y = source { print(y) }",
        ),
        (
            "guard let x = source else { return }; p(x)",
            "guard let y = source else { return }; p(y)",
        ),
        (
            "if let item = source { use(item) } else { use(item) }",
            "if let y = source { use(y) } else { use(item) }",
        ),
    ] {
        assert_eq!(
            classify_swift(
                &format!("func f() {{ {a} }}"),
                &format!("func f() {{ {b} }}")
            )
            .class,
            RenameOnly,
            "{a}"
        );
    }
    for (a, b) in [
        (
            "for item in items { print(item) }; p(item)",
            "for value in items { print(value) }; p(value)",
        ),
        (
            "if let x = source { print(x) }",
            "if let y = other { print(y) }",
        ),
        ("if let x { print(x) }", "if let y { print(y) }"),
    ] {
        assert_eq!(
            classify_swift(
                &format!("func f() {{ {a} }}"),
                &format!("func f() {{ {b} }}")
            )
            .class,
            Semantic,
            "{a}"
        );
    }
}

#[test]
fn interpolation_separates_swift_expressions_from_literal_text() {
    let source = r#"func f(){ let x = 1; print("x \(x)") }"#;
    let commented = r#"func f(){ let x = 1; print("x \(x /* comment */)") }"#;
    assert_eq!(swift(source), swift(commented));
    assert_eq!(classify_swift(source, commented).class, FormatOnly);
    for (after, class) in [
        (r#"func f(){ let y = 1; print("x \(y)") }"#, RenameOnly),
        (r#"func f(){ let y = 1; print("x \(x)") }"#, Semantic),
        (r#"func f(){ let x = 1; print("x  \(x)") }"#, Semantic),
        (
            r#"func f(){ let x = 1; print("x /* comment */\(x)") }"#,
            Semantic,
        ),
    ] {
        assert_eq!(classify_swift(source, after).class, class, "{after}");
    }
    assert_eq!(
        classify_swift(
            r##"let x = 1; print(#"\#(x)"#)"##,
            r##"let a = 1; print(#"\#(a)"#)"##
        )
        .class,
        RenameOnly
    );
}

#[test]
fn tuple_and_multiple_bindings_follow_declaration_order() {
    let source = "func f(){ let (x,y) = (1,2); print(x,y) }";
    assert_eq!(
        classify_swift(source, "func f(){ let (a,b) = (1,2); print(a,b) }").class,
        RenameOnly
    );
    assert_eq!(
        classify_swift(source, "func f(){ let (a,b) = (1,2); print(b,a) }").class,
        Semantic
    );
    assert_eq!(
        classify_swift(
            "func f(){ let x=1,y=x; print(x,y) }",
            "func f(){ let a=1,b=a; print(a,b) }"
        )
        .class,
        RenameOnly
    );
    assert_eq!(
        classify_swift(
            "func f(){ let (x,(_,y))=pair; print(x,y) }",
            "func f(){ let (a,(_,b))=pair; print(a,b) }"
        )
        .class,
        RenameOnly
    );
}

#[test]
fn nested_functions_are_visible_in_their_body_and_enclosing_block() {
    for (before, after, class) in [
        (
            "func f(){ func inner() {} ; inner() }",
            "func f(){ func local() {} ; local() }",
            RenameOnly,
        ),
        (
            "func f(){ func inner() {} ; inner() }",
            "func f(){ func local() {}; local() }",
            RenameOnly,
        ),
        (
            "func f(){ func inner() {}; inner() }",
            "func f(){ func local() {}; local() }",
            RenameOnly,
        ),
        (
            "func f(){ func inner(_ x:Int){ inner(x) }; inner(0) }",
            "func f(){ func local(_ y:Int){ local(y) }; local(0) }",
            RenameOnly,
        ),
        (
            "func f(){ func inner() {}; inner() }",
            "func f(){ func local() {}; inner() }",
            Semantic,
        ),
        (
            "func f(){ if ok { func inner() {}; inner() }; inner() }",
            "func f(){ if ok { func local() {}; local() }; local() }",
            Semantic,
        ),
    ] {
        assert_eq!(classify_swift(before, after).class, class, "{after}");
    }
}

#[test]
fn conditional_patterns_bind_after_the_initializer() {
    for (before, after, class) in [
        (
            "if let (x,y) = p { print(x,y) }",
            "if let (a,b) = p { print(a,b) }",
            RenameOnly,
        ),
        (
            "guard let (x,y) = p else { return }; print(x,y)",
            "guard let (a,b) = p else { return }; print(a,b)",
            RenameOnly,
        ),
        (
            "if let (x,y) = p, x > 0 { print(x,y) }",
            "if let (a,b) = p, a > 0 { print(a,b) }",
            RenameOnly,
        ),
        (
            "guard case .some(let x) = p else { return }; print(x)",
            "guard case .some(let y) = p else { return }; print(y)",
            RenameOnly,
        ),
        (
            "if case let .some(x) = p { print(x) }",
            "if case let .some(y) = p { print(y) }",
            RenameOnly,
        ),
        (
            "if let (x,y) = x { print(x,y) }",
            "if let (a,b) = a { print(a,b) }",
            Semantic,
        ),
        (
            "guard let (x,y) = p else { print(x); return }; print(x)",
            "guard let (a,b) = p else { print(a); return }; print(a)",
            Semantic,
        ),
        (
            "if case let .one(x) = p { print(x) }",
            "if case let .two(y) = p { print(y) }",
            Semantic,
        ),
    ] {
        assert_eq!(
            classify_swift(
                &format!("func f(){{ {before} }}"),
                &format!("func f(){{ {after} }}")
            )
            .class,
            class,
            "{after}"
        );
    }
}

#[test]
fn switch_and_catch_bind_only_payload_names_within_one_branch() {
    for (before, after, class) in [
        (
            "switch p { case let .some(x): print(x); case .none: break }",
            "switch p { case let .some(y): print(y); case .none: break }",
            RenameOnly,
        ),
        (
            "switch p { case .some(let x) where x > 0: print(x); default: break }",
            "switch p { case .some(let y) where y > 0: print(y); default: break }",
            RenameOnly,
        ),
        (
            "switch p { case let .one(x): print(x); default: print(x) }",
            "switch p { case let .one(y): print(y); default: print(y) }",
            Semantic,
        ),
        (
            "switch p { case let .one(x): print(x); default: break }",
            "switch p { case let .two(y): print(y); default: break }",
            Semantic,
        ),
        (
            "do { try work() } catch let x { print(x) }",
            "do { try work() } catch let y { print(y) }",
            RenameOnly,
        ),
        (
            "do { try work() } catch Failure.code(let x) where x > 1 { print(x) }",
            "do { try work() } catch Failure.code(let y) where y > 1 { print(y) }",
            RenameOnly,
        ),
    ] {
        assert_eq!(
            classify_swift(
                &format!("func f(){{ {before} }}"),
                &format!("func f(){{ {after} }}")
            )
            .class,
            class,
            "{after}"
        );
    }
}

#[test]
fn forward_calls_and_named_captures_are_local() {
    for (before, after, class) in [
        (
            "func f(){ inner(); func inner() {} }",
            "func f(){ local(); func local() {} }",
            RenameOnly,
        ),
        (
            "func f(){ use { [x = source] in print(x) } }",
            "func f(){ use { [y = source] in print(y) } }",
            RenameOnly,
        ),
        (
            "func f(){ use { [x = source] in print(x) }; print(x) }",
            "func f(){ use { [y = source] in print(y) }; print(y) }",
            Semantic,
        ),
        (
            "func f(){ use { [x] in print(x) } }",
            "func f(){ use { [y] in print(y) } }",
            Semantic,
        ),
    ] {
        assert_eq!(classify_swift(before, after).class, class, "{after}");
    }
}
