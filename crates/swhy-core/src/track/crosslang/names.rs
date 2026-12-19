//! Type-free subset of Swift's Clang importer and getObjCSelector.
//! See THIRD_PARTY.md for the source revision and license.
use super::words::{PREPOSITIONS, VERBS};
use crate::parse::skeleton::split_words;
use std::collections::BTreeSet;

fn prep(s: &str) -> bool {
    PREPOSITIONS.binary_search(&s).is_ok()
}
fn lower(s: &str) -> String {
    let n = split_words(s).first().map_or(0, String::len);
    match s.split_at_checked(n) {
        Some((a, b)) => format!("{}{b}", a.to_ascii_lowercase()),
        None => s.into(),
    }
}
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|x| format!("{}{}", x.to_ascii_uppercase(), c.as_str()))
        .unwrap_or_default()
}

pub(super) fn reverse(name: &str, throws: bool, asynchronous: bool) -> String {
    let Some((base, args)) = name.trim_end_matches(')').split_once('(') else {
        return name.into();
    };
    let mut labels = args.split_terminator(':');
    let mut sel = base.to_string();
    let first = labels.next();
    if let Some(label) = first {
        if label != "_" {
            if !split_words(label).first().is_some_and(|s| prep(s))
                && !split_words(base).last().is_some_and(|s| prep(s))
            {
                sel.push_str("With");
            }
            sel.push_str(&capital(label));
        }
        sel.push(':');
        for l in labels {
            if l != "_" {
                sel.push_str(l);
            }
            sel.push(':');
        }
    }
    if asynchronous {
        sel.push_str(if first.is_none() {
            "WithCompletionHandler:"
        } else {
            "completionHandler:"
        });
    } else if throws {
        sel.push_str(if first.is_none() {
            "AndReturnError:"
        } else {
            "error:"
        });
    }
    sel
}

fn variants(out: &mut BTreeSet<String>, head: &str, labels: &[&str], bool_arg: bool) {
    let rest = labels
        .iter()
        .skip(1)
        .map(|s| format!("{s}:"))
        .collect::<String>();
    if labels.is_empty() {
        out.insert(format!("{}()", lower(head)));
        return;
    }
    let mut add = |base: &str, label: &str| {
        if !label.is_empty() && !base.is_empty() {
            out.insert(format!("{}({}:{rest})", lower(base), lower(label)));
        }
    };
    add(head, "_");
    if bool_arg && let Some(base) = head.strip_suffix("Animated") {
        add(base, "animated");
    }
    if let Some(label) = head.strip_prefix("initWith") {
        add("init", label);
    }
    let words = split_words(head);
    if !head.is_ascii() || head.contains('_') {
        return;
    }
    let Some(i) = words.iter().rposition(|w| prep(w)) else {
        return;
    };
    if i == 0 {
        return;
    }
    let p = words[i].as_str();
    let next = words.get(i + 1).map(String::as_str);
    if (p == "in" && words[i - 1] == "plug")
        || matches!(
            (p, next),
            ("with", Some("error" | "no"))
                | ("to", Some("visible" | "backing"))
                | ("from", Some("backing"))
        )
    {
        return;
    }
    let at = words[..i].iter().map(String::len).sum::<usize>();
    let (base, label) = head.split_at(at);
    let tail = &label[p.len()..];
    if matches!(p, "with" | "using") {
        add(base, tail)
    } else {
        add(base, label);
        if !tail.is_empty() {
            add(base, p);
            add(&head[..at + p.len()], "_");
            if VERBS.binary_search(&words[0].as_str()).is_ok() {
                add(&head[..at + p.len()], tail);
            }
        }
    }
}

pub(super) fn predict(
    selector: &str,
    class: &str,
    factory: bool,
    signature: &str,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let labels: Vec<_> = selector.split_terminator(':').collect();
    let Some(&head) = labels.first() else {
        return out;
    };
    let args = if selector.ends_with(':') {
        &labels[..]
    } else {
        &[]
    };
    variants(&mut out, head, args, signature.contains("BOOL"));
    if factory
        && let Some((prefix, tail)) = head.split_once("With")
        && !prefix.is_empty()
        && class.ends_with(&capital(prefix))
    {
        variants(&mut out, &format!("initWith{tail}"), args, false);
    }
    if let Some((last, remaining)) = args.split_last() {
        let compact = signature.split_whitespace().collect::<String>();
        let end = compact.rsplit_once(':').map_or("", |(_, end)| end);
        if end.contains("NSError") && end.matches('*').count() >= 2 {
            let stem = head
                .strip_suffix("AndReturnError")
                .or_else(|| head.strip_suffix("WithError"))
                .unwrap_or(head);
            variants(&mut out, stem, remaining, false);
        }
        if end.contains('^') {
            for suffix in [
                "WithCompletionHandler",
                "WithCompletionBlock",
                "WithCompletion",
                "WithBlock",
                "CompletionHandler",
                "CompletionBlock",
                "Completion",
                "Handler",
                "Callback",
                "Block",
                "Reply",
            ] {
                if last
                    .to_ascii_lowercase()
                    .ends_with(&suffix.to_ascii_lowercase())
                    || end.ends_with(&lower(suffix))
                {
                    let stem = head.strip_suffix(suffix).unwrap_or(head);
                    variants(&mut out, stem, remaining, false);
                    if let Some(base) = stem.strip_prefix("get") {
                        variants(&mut out, base, remaining, false);
                    }
                    break;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_examples() {
        for (name, sel) in [
            ("init(name:)", "initWithName:"),
            ("foo(bar:baz:)", "fooWithBar:baz:"),
            ("foo(_:baz:)", "foo:baz:"),
            ("foo()", "foo"),
            ("foo(for:)", "fooFor:"),
        ] {
            assert_eq!(reverse(name, false, false), sel);
        }
        assert_eq!(reverse("save()", true, false), "saveAndReturnError:");
        assert_eq!(reverse("load(_:)", false, true), "load:completionHandler:");
    }
    #[test]
    fn importer_examples() {
        for (sel, name) in [
            ("dismissAnimated:", "dismiss(animated:)"),
            ("loadCardsForUser:", "loadCards(for:)"),
            ("URLForKey:", "url(forKey:)"),
            ("documentForURL:", "document(for:)"),
            ("documentForURL:", "documentFor(_:)"),
        ] {
            assert!(predict(sel, "", false, "BOOL").contains(name), "{sel}");
        }
        for sel in [
            "plugIn:",
            "moveToVisible:",
            "moveToBacking:",
            "moveFromBacking:",
            "saveWithError:",
            "loadWithNo:",
        ] {
            assert_eq!(predict(sel, "", false, "").len(), 1);
        }
    }
}
