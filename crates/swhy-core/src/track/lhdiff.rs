//! Text fallback. Only the fifteen closest fingerprints need edit distance.
// Removing equal ends preserves Levenshtein distance. Normalization still
// uses the original character lengths, including for non-ASCII source.
fn similarity(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    let len = a.chars().count().max(b.chars().count());
    let prefix = a
        .chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum::<usize>();
    let (a, b) = (&a[prefix..], &b[prefix..]);
    let suffix = a
        .chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum::<usize>();
    1.0 - strsim::levenshtein(&a[..a.len() - suffix], &b[..b.len() - suffix]) as f64 / len as f64
}

fn simhash(text: &str) -> u64 {
    let mut votes = [0i32; 64];
    for gram in text.as_bytes().windows(text.len().clamp(1, 3)) {
        let hash = u64::from_le_bytes(blake3::hash(gram).as_bytes()[..8].try_into().unwrap());
        for (i, v) in votes.iter_mut().enumerate() {
            *v += if hash >> i & 1 == 0 { -1 } else { 1 };
        }
    }
    votes
        .iter()
        .enumerate()
        .fold(0, |h, (i, v)| h | (u64::from(*v > 0) << i))
}

pub(super) struct Text {
    pub lines: Vec<String>,
    context: Vec<String>,
    hashes: Vec<u64>,
}

impl Text {
    pub fn new(lines: &[&str]) -> Self {
        let lines: Vec<String> = lines
            .iter()
            .map(|s| s.split_whitespace().collect())
            .collect();
        let context: Vec<_> = (0..lines.len())
            .map(|i| {
                lines[i.saturating_sub(4)..i].concat()
                    + &lines[i + 1..(i + 5).min(lines.len())].concat()
            })
            .collect();
        let hashes = lines
            .iter()
            .zip(&context)
            .map(|(s, c)| simhash(s) ^ simhash(c).rotate_left(32))
            .collect();
        Self {
            lines,
            context,
            hashes,
        }
    }

    /// Return the first row and number of rows on each side.
    pub fn best(&self, new: &Self, j: usize, used: &[bool]) -> Option<(usize, usize, usize)> {
        let mut candidates: Vec<_> = self
            .hashes
            .iter()
            .enumerate()
            .filter(|(i, _)| !used[*i])
            .map(|(i, h)| ((h ^ new.hashes[j]).count_ones(), i.abs_diff(j), i))
            .collect();
        if candidates.len() > 15 {
            candidates.select_nth_unstable(15);
            candidates.truncate(15);
        }
        candidates.sort_unstable();
        let mut winner = None;
        let mut score = 0.45;
        for (_, _, i) in candidates.into_iter().take(15) {
            let a = &self.lines[i];
            let b = &new.lines[j];
            let plain = similarity(a, b);
            let single = 0.6 * plain + 0.4 * similarity(&self.context[i], &new.context[j]);
            if single > score {
                winner = Some((i, 1, 1));
                score = single;
            }
            if score == 1.0 {
                break;
            }
            if plain == 1.0 {
                continue;
            }
            for n in 2..=8 {
                for (left, right) in [(1, n), (n, 1)] {
                    if i + left > self.lines.len()
                        || j + right > new.lines.len()
                        || used[i..i + left].contains(&true)
                    {
                        continue;
                    }
                    let x = self.lines[i..i + left].concat();
                    let y = new.lines[j..j + right].concat();
                    if x.len() <= a.len() && y.len() <= b.len() {
                        continue;
                    }
                    // Each edit changes the character count by at most one.
                    let (m, n) = (x.chars().count(), y.chars().count());
                    let upper = 1.0 - m.abs_diff(n) as f64 / m.max(n) as f64;
                    if upper < 0.85 || upper <= score || upper <= plain {
                        continue;
                    }
                    let joined = similarity(&x, &y);
                    if joined >= 0.85 && joined > score && joined > plain {
                        winner = Some((i, left, right));
                        score = joined;
                    }
                }
            }
        }
        winner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn score_matches_untrimmed_levenshtein() {
        let cases = [
            "",
            "a",
            "ab",
            "abc",
            "😀a😀",
            "😀😀",
            "let имя = 1",
            "let имя = 11",
            "let имя = 2",
        ];
        for a in cases {
            for b in cases {
                assert_eq!(similarity(a, b), strsim::normalized_levenshtein(a, b));
            }
        }
    }

    #[test]
    fn splits_and_joins_up_to_eight_lines() {
        let a = Text::new(&["abc def ghi jkl mno pqr stu vwx"]);
        let b = Text::new(&["abc", "def", "ghi", "jkl", "mno", "pqr", "stu", "vwx"]);
        assert_eq!(a.best(&b, 0, &[false]), Some((0, 1, 8)));
        assert_eq!(b.best(&a, 0, &[false; 8]), Some((0, 8, 1)));
        assert_eq!(a.best(&Text::new(&["xyz"]), 0, &[false]), None);
    }
}
