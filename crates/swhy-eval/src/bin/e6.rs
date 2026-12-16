//! JSONL driver. Corpus collection, labels and run metadata live in eval/.
use serde::Deserialize;
use serde_json::json;
use std::io::{self, BufRead};
use swhy_core::{classify::classify_swift, model::ChangeClass, parse::canon::swift};

#[derive(Deserialize)]
struct Pair {
    before: String,
    after: String,
    class: Option<ChangeClass>,
    source: Option<String>,
}

fn main() {
    let property = std::env::args().nth(1).as_deref() == Some("--property");
    let (mut tp, mut tn, mut fp, mut missed, mut concurrency, mut concurrency_technical) =
        (0, 0, 0, 0, 0, 0);
    let mut false_positives = Vec::new();
    let mut false_negatives = Vec::new();
    for (index, line) in io::stdin().lock().lines().enumerate() {
        let pair: Pair = serde_json::from_str(&line.unwrap()).unwrap();
        if property {
            assert_eq!(swift(&pair.before), swift(&pair.after), "{:?}", pair.source);
            continue;
        }
        let change = classify_swift(&pair.before, &pair.after);
        let predicted = change.class.technical();
        if change.concurrency {
            concurrency += 1;
            if predicted {
                concurrency_technical += 1;
            }
        }
        match (pair.class.unwrap().technical(), predicted) {
            (true, true) => tp += 1,
            (false, false) => tn += 1,
            (true, false) => {
                missed += 1;
                false_negatives.push(index + 1)
            }
            (false, true) => {
                fp += 1;
                false_positives.push(index + 1)
            }
        }
    }
    if !property {
        println!(
            "{}",
            json!({"tp":tp,"tn":tn,"fp":fp,"fn":missed,"total":tp+tn+fp+missed,
            "fp_pairs":false_positives,"fn_pairs":false_negatives,
            "precision":f64::from(tp)/f64::from((tp+fp).max(1)),
            "recall":f64::from(tp)/f64::from((tp+missed).max(1)),
            "concurrency":concurrency,"concurrency_technical":concurrency_technical})
        );
    }
}
