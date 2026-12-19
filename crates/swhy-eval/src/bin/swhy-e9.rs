//! E9: conditional method retrieval within a form A file pair.
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    path::Path,
};
use swhy_core::{
    model::SymbolKind,
    parse::{ParsedSymbol, parse_source},
    track::crosslang::{Mode, Weights, is_nsobject, select},
};
use swhy_eval::{repos::Repo, result_for_workspace, write_result};

const LABELS: &str = include_str!("../../../../eval/e9.tsv");
const SILVER: &str = include_str!("../../../../eval/e9-silver.tsv");

struct Case {
    swift: ParsedSymbol,
    nsobject: bool,
    expected: String,
    file: usize,
}

#[derive(Default)]
struct Score {
    correct: u32,
    wrong: u32,
    missed: u32,
}
impl Score {
    fn record(&mut self, expected: &str, actual: Option<&str>) {
        match actual {
            Some(key) if key == expected => self.correct += 1,
            Some(_) => self.wrong += 1,
            None => self.missed += 1,
        }
    }
    fn total(&self) -> u32 {
        self.correct + self.wrong + self.missed
    }
    fn f1(&self) -> f64 {
        2. * f64::from(self.correct) / f64::from(self.total() + self.correct + self.wrong)
    }
    fn metrics(&self) -> Value {
        let answers = self.correct + self.wrong;
        json!({"correct":self.correct,"wrong":self.wrong,"abstained":self.missed,
            "precision":(answers>0).then(||f64::from(self.correct)/f64::from(answers)),
            "recall":f64::from(self.correct)/f64::from(self.total()),"f1":self.f1()})
    }
}

type Label = (&'static str, &'static str, &'static str);
fn groups() -> BTreeMap<&'static str, Vec<Label>> {
    let silver: BTreeSet<_> = SILVER.lines().collect();
    let mut groups = BTreeMap::new();
    let mut commits = BTreeMap::new();
    let mut queries = BTreeSet::new();
    for row in LABELS.lines() {
        let (split, rest) = row.split_once('\t').unwrap();
        let (file, swift) = rest.rsplit_once('\t').unwrap();
        let (file, objc) = file.rsplit_once('\t').unwrap();
        let sha = file.split_once('\t').unwrap().0;
        assert!(silver.contains(file) && matches!(split, "train" | "test"));
        assert_eq!(*commits.entry(sha).or_insert(split), split, "split leak");
        assert!(queries.insert((file, swift)), "duplicate query");
        groups
            .entry(file)
            .or_insert_with(Vec::new)
            .push((split, objc, swift));
    }
    groups
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let repo = Repo::find("Signal-iOS")?;
    let git = repo.open()?;
    let mut candidates = Vec::new();
    let mut train = Vec::new();
    let mut test = Vec::new();
    for (file, labels) in groups() {
        let mut fields = file.split('\t');
        let (sha, old, new) = (
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
        );
        let before = parse_source(old, &git.bytes(&["show", &format!("{sha}^:{old}")])?);
        let after = parse_source(new, &git.bytes(&["show", &format!("{sha}:{new}")])?);
        let methods: Vec<_> = before
            .symbols
            .into_iter()
            .filter(|s| !s.decl_only && s.snapshot.kind == SymbolKind::ObjCMethod)
            .collect();
        for (split, expected, key) in labels {
            assert!(
                methods.iter().any(|m| m.snapshot.key.as_str() == expected),
                "{sha} {expected}"
            );
            let swift = after
                .symbols
                .iter()
                .find(|s| !s.decl_only && s.snapshot.key.as_str() == key)
                .ok_or_else(|| format!("{sha} {key}"))?;
            let cases = if split == "train" {
                &mut train
            } else {
                &mut test
            };
            cases.push(Case {
                swift: swift.clone(),
                nsobject: is_nsobject(swift, &after),
                expected: expected.into(),
                file: candidates.len(),
            });
        }
        candidates.push(methods);
    }
    assert_eq!((train.len(), test.len()), (100, 100));
    let measure = |cases: &[Case], mode: Mode, weights: Weights| {
        let mut score = Score::default();
        let mut predictions = Vec::new();
        for case in cases {
            let pool = &candidates[case.file];
            let key = select(&case.swift, case.nsobject, pool, mode, weights)
                .map(|(i, _)| pool[i].snapshot.key.as_str());
            score.record(&case.expected, key);
            predictions.push(key);
        }
        (score, predictions)
    };
    let mut grid = Vec::new();
    let mut best = None;
    for features in [
        [0.35, 0.25, 0.25, 0.10, 0.05],
        [0.25, 0.20, 0.40, 0.10, 0.05],
        [0.45, 0.20, 0.20, 0.10, 0.05],
    ] {
        for threshold in [0.5, 0.4, 0.6] {
            let w = Weights {
                features,
                threshold,
            };
            let (score, _) = measure(&train, Mode::Combined, w);
            grid.push(json!({"features":features,"threshold":threshold,"train":score.metrics()}));
            if best.is_none_or(|(f, _)| score.f1() > f) {
                best = Some((score.f1(), w));
            }
        }
    }
    let (_, w) = best.unwrap();
    let defaults = Weights::default();
    if defaults.features != w.features || defaults.threshold != w.threshold {
        return Err(format!("production weights differ from train optimum {w:?}").into());
    }
    let mut metrics = json!({"grid":grid});
    for (name, mode) in [
        ("names", Mode::Names),
        ("skeleton", Mode::Skeleton),
        ("combined", Mode::Combined),
    ] {
        let (score, keys) = measure(&test, mode, w);
        metrics[name] = score.metrics();
        metrics["predictions"][name] = json!(keys);
    }
    metrics["predictions"]["swift"] = json!(
        test.iter()
            .map(|x| &x.swift.snapshot.key)
            .collect::<Vec<_>>()
    );
    let params = json!({"repo":repo.name,"pin":repo.sha,"silver":SILVER.lines().count(),"labels":"eval/e9.tsv","annotation":"agent, pending human review","pool":"all definitions in the paired .m file","features":w.features,"threshold":w.threshold,"train":train.len(),"test":test.len()});
    println!("{params}\n{}", metrics["combined"]);
    write_result(
        Path::new(&env::args().nth(1).ok_or("missing output file")?),
        &result_for_workspace("eval/e9.sh", params, metrics),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disjoint_samples() {
        let labels: Vec<_> = groups().into_values().flatten().collect();
        for split in ["train", "test"] {
            assert_eq!(labels.iter().filter(|v| v.0 == split).count(), 100);
        }
    }
    #[test]
    fn wrong_method_loses_both_precision_and_recall() {
        let mut s = Score::default();
        s.record("a", Some("a"));
        s.record("b", Some("c"));
        s.record("c", None);
        assert_eq!(s.metrics()["precision"], 0.5);
        assert_eq!(s.metrics()["recall"], 1. / 3.);
        assert_eq!(s.f1(), 0.4);
    }
}
