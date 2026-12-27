//! Test discovery from Swift declarations, reusing E2 signatures and E5 modules.
use crate::{
    git::repo::{GitError, Repo},
    model::{Lang, SymbolKey, SymbolKind, TestFramework},
    parse,
    track::modules::Rules,
};
use gix::ObjectId;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Test {
    pub id: String,
    pub key: SymbolKey,
    pub path: String,
    pub framework: TestFramework,
    pub target: String,
}

#[derive(Default)]
struct Index {
    parents: BTreeMap<(String, String), String>,
    methods: Vec<(String, Test)>,
}
impl Index {
    fn read(
        &mut self,
        parser: &mut tree_sitter::Parser,
        path: &str,
        target: &str,
        data: &[u8],
    ) -> bool {
        let (decls, errors, tree) = parse::swift::parse(parser, data, false);
        let Some(tree) = tree else { return false };
        for d in decls {
            let Some(node) = tree
                .root_node()
                .named_descendant_for_byte_range(d.range.start, d.range.end)
            else {
                continue;
            };
            let text = |n: tree_sitter::Node| n.utf8_text(data).unwrap_or("").trim();
            let mut cursor = node.walk();
            if d.kind == SymbolKind::Type {
                if let Some(base) = node
                    .named_children(&mut cursor)
                    .find(|n| n.kind() == "inheritance_specifier")
                {
                    self.parents.insert(
                        (target.into(), d.name),
                        text(base).rsplit('.').next().unwrap_or("").into(),
                    );
                }
                continue;
            }
            if d.decl_only || !matches!(d.kind, SymbolKind::Method | SymbolKind::Function) {
                continue;
            }
            let swift = node
                .named_children(&mut cursor)
                .filter(|n| n.kind() == "modifiers")
                .any(|mods| {
                    let mut c = mods.walk();
                    mods.named_children(&mut c).any(|n| {
                        n.kind() == "attribute"
                            && text(n)
                                .split(['(', ' ', '\n'])
                                .next()
                                .is_some_and(|s| matches!(s, "@Test" | "@Testing.Test"))
                    })
                });
            let framework = if swift {
                TestFramework::SwiftTesting
            } else if d.name.starts_with("test") && d.params.is_empty() && !d.container.is_empty() {
                TestFramework::XCTest
            } else {
                continue;
            };
            let key = SymbolKey(parse::symbols::base_key(
                Lang::Swift,
                &d.container,
                &d.name,
                d.kind,
            ));
            let suite = d.container.last().cloned().unwrap_or_default();
            let id = std::iter::once(target.to_string())
                .chain(d.container)
                .chain([d.name])
                .collect::<Vec<_>>()
                .join("/");
            self.methods.push((
                suite,
                Test {
                    id,
                    key,
                    path: path.into(),
                    target: target.into(),
                    framework,
                },
            ));
        }
        !errors
    }
    fn finish(self) -> Vec<Test> {
        let mut tests = Vec::new();
        for (suite, test) in self.methods {
            if test.framework == TestFramework::XCTest {
                let mut class = suite.as_str();
                let mut seen = BTreeSet::new();
                while class != "XCTestCase" && seen.insert(class) {
                    let Some(parent) = self.parents.get(&(test.target.clone(), class.into()))
                    else {
                        break;
                    };
                    class = parent;
                }
                if class != "XCTestCase" {
                    continue;
                }
            }
            tests.push(test);
        }
        tests.sort_by(|a, b| a.id.cmp(&b.id));
        tests
    }
}

fn parser() -> tree_sitter::Parser {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_swift::LANGUAGE.into())
        .expect("pinned Swift grammar");
    parser
}

pub(super) fn discover(
    repo: &Repo,
    start: ObjectId,
    rules: &Rules,
    warnings: &mut Vec<String>,
) -> Result<Vec<Test>, GitError> {
    let mut index = Index::default();
    let mut parser = parser();
    for (path, oid) in repo.files(start, "")? {
        if !path.ends_with(".swift") {
            continue;
        }
        let test_path = path.to_ascii_lowercase().contains("test");
        let data = repo.blob(oid)?;
        if !test_path && !data.windows(5).any(|w| w == b"@Test" || w == b"XCTes") {
            continue;
        }
        let Some(target) = rules
            .resolve(repo, start, &path)?
            .filter(|s| s != ".")
            .or_else(|| {
                path.split('/')
                    .find(|s| s.ends_with("Tests"))
                    .map(str::to_owned)
            })
            .or_else(|| {
                std::path::Path::new(&path)
                    .file_stem()?
                    .to_str()
                    .map(str::to_owned)
            })
        else {
            continue;
        };
        if !index.read(&mut parser, &path, &target, &data) {
            warnings.push(format!("test_parse: {path}"));
        }
    }
    Ok(index.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frameworks() {
        let mut index = Index::default();
        let mut p = parser();
        assert!(index.read(
            &mut p,
            "Base.swift",
            "AppTests",
            b"class Base: XCTestCase {}"
        ));
        assert!(index.read(
            &mut p,
            "Tests.swift",
            "AppTests",
            br#"
 class Child: Base {
 func testOK() {}
 func testWith(_ x:Int) {}
 }
 @Suite struct Outer {
 struct Inner { @Test(arguments: [1]) func value(_ x: Int) {} }
 }
 @Test func global() {}
 "#
        ));
        assert!(index.read(
            &mut p,
            "Other.swift",
            "OtherTests",
            b"class Other: Base { func testNo() {} }"
        ));
        assert_eq!(
            index.finish().into_iter().map(|t| t.id).collect::<Vec<_>>(),
            [
                "AppTests/Child/testOK()",
                "AppTests/Outer/Inner/value(_:)",
                "AppTests/global()"
            ]
        );
    }
}
