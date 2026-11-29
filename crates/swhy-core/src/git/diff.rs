//! Line mapping through imara-diff hunks (docs/TZ.md, E3 step 4).
//!
//! [`hunks`] diffs two versions of a file the way the specification fixes:
//! Histogram, then `postprocess_lines`. The rest of the module carries a set
//! of lines from a commit to its parent across those hunks, with the same
//! rules as `git log -L` (git's `line-log.c`):
//!
//! - a hunk *touches* the set when its new side overlaps it; a pure deletion
//!   touches it only strictly inside a range ([`touched`]);
//! - the commit takes the blame for the new side of every touched hunk; in the
//!   parent the set continues with the *whole* old side of those hunks;
//! - every other line moves by the net size of the hunks above it.
//!
//! [`RangeSet`] and [`map_across`] are a line-for-line port of those rules.
//! [`Tracked`] does the same and also remembers, for every line, which lines
//! of the start revision it descends from: that is how an event knows which
//! requested lines it touched. A property test checks that both give the same
//! sets.

use std::{ops::Range, sync::Arc};

use imara_diff::{Algorithm, Diff, InternedInput};

/// One change between two versions of a file: lines `before` of the old
/// version were replaced by lines `after` of the new one. 0-based,
/// half-open, as `imara_diff::Hunk`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hunk {
    pub before: Range<u32>,
    pub after: Range<u32>,
}

impl Hunk {
    fn net(&self) -> i64 {
        i64::from(self.before.end - self.before.start)
            - i64::from(self.after.end - self.after.start)
    }
}

/// A diff computed outside the crate: hunks turning the first text into the
/// second.
pub type HunkFn = fn(&[u8], &[u8]) -> Vec<Hunk>;

/// How hunks are computed.
#[derive(Debug, Clone, Copy, Default)]
pub enum LineDiff {
    /// Histogram and `postprocess_lines`: the diff of docs/TZ.md (E3, step
    /// 4). Used by every query.
    #[default]
    Histogram,
    /// Myers and `postprocess_no_heuristic`, close to git's xdiff without
    /// the indent heuristic, which is what `git log -L` uses. Only for the
    /// analysis of differences from git in `eval/`.
    Myers,
    /// Hunks from a function outside the crate; `eval/` passes git's own
    /// diff to tell differences of the diff from differences of the walk.
    External(HunkFn),
}

/// Number of lines in `data`, counted as git and imara-diff count them: a
/// last line without a newline is a line; an empty file has none.
pub fn line_count(data: &[u8]) -> u32 {
    let newlines = data.iter().filter(|b| **b == b'\n').count();
    let partial = usize::from(data.last().is_some_and(|b| *b != b'\n'));
    u32::try_from(newlines + partial).unwrap_or(u32::MAX)
}

/// Hunks turning `before` into `after`, in order.
pub fn hunks(before: &[u8], after: &[u8], how: LineDiff) -> Vec<Hunk> {
    if let LineDiff::External(f) = how {
        return f(before, after);
    }
    let input = InternedInput::new(before, after);
    let diff = match how {
        LineDiff::Histogram => {
            let mut d = Diff::compute(Algorithm::Histogram, &input);
            d.postprocess_lines(&input);
            d
        }
        LineDiff::Myers | LineDiff::External(_) => {
            let mut d = Diff::compute(Algorithm::Myers, &input);
            d.postprocess_no_heuristic(&input);
            d
        }
    };
    diff.hunks()
        .map(|h| Hunk {
            before: h.before,
            after: h.after,
        })
        .collect()
}

/// A set of lines in git's `range_set` form: sorted, non-empty ranges with
/// at least one line between neighbours. 0-based, half-open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct RangeSet(Vec<Range<u32>>);

impl RangeSet {
    /// Sorts and merges `ranges`; empty ranges are dropped, overlapping and
    /// adjacent ones merged (git's `sort_and_merge_range_set`).
    pub fn new(ranges: impl IntoIterator<Item = Range<u32>>) -> Self {
        let mut ranges: Vec<Range<u32>> = ranges.into_iter().filter(|r| r.start < r.end).collect();
        ranges.sort_by_key(|r| (r.start, r.end));
        let mut out: Vec<Range<u32>> = Vec::with_capacity(ranges.len());
        for r in ranges {
            match out.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => out.push(r),
            }
        }
        Self(out)
    }

    pub fn ranges(&self) -> &[Range<u32>] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of lines.
    pub fn len(&self) -> u32 {
        self.0.iter().map(|r| r.end - r.start).sum()
    }

    pub fn contains(&self, line: u32) -> bool {
        self.0.iter().any(|r| r.contains(&line))
    }

    /// Union (git's `range_set_union`).
    pub fn union(&self, other: &Self) -> Self {
        Self::new(self.0.iter().chain(&other.0).cloned())
    }
}

/// git's `ranges_overlap`. A pure deletion is an empty range: it overlaps
/// only a range that holds lines on both of its sides.
fn overlaps(a: &Range<u32>, b: &Range<u32>) -> bool {
    !(a.end <= b.start || b.end <= a.start)
}

/// Indices of the hunks whose new side touches `rs` (git's
/// `diff_ranges_filter_touched`). The loop is git's: it moves to the next
/// range only when a hunk starts *after* the end of the current one, so a
/// hunk that starts right at the end of a range and reaches into the next
/// range is not counted, exactly as `git log -L` does not count it.
pub fn touched(hunks: &[Hunk], rs: &RangeSet) -> Vec<usize> {
    let ranges = rs.ranges();
    let mut out = Vec::new();
    if ranges.is_empty() {
        return out;
    }
    let mut j = 0;
    for (i, h) in hunks.iter().enumerate() {
        while h.after.start > ranges[j].end {
            j += 1;
            if j == ranges.len() {
                return out;
            }
        }
        if overlaps(&h.after, &ranges[j]) {
            out.push(i);
        }
    }
    out
}

/// git's `range_set_difference`: the ranges of `a` without the lines of
/// `b`. An empty range of `b` splits a range of `a` in two.
fn difference(a: &[Range<u32>], b: &[Range<u32>]) -> Vec<Range<u32>> {
    let mut out = Vec::new();
    let mut j = 0;
    for r in a {
        let (mut start, end) = (r.start, r.end);
        while start < end {
            while j < b.len() && start >= b[j].end {
                j += 1;
            }
            if j >= b.len() || end < b[j].start {
                out.push(start..end);
                break;
            }
            if start >= b[j].start {
                start = b[j].end;
            } else if end > b[j].start {
                out.push(start..b[j].start);
                start = b[j].end;
            } else {
                // `end == b[j].start`: git cannot get here (a touched hunk
                // never starts at the end of a range); stop instead of
                // looping.
                out.push(start..end);
                break;
            }
        }
    }
    out
}

/// Net size (`before` − `after`) of all hunks whose new side starts at or
/// above `line` (git's `range_set_shift_diff` offset).
fn offset_at(hunks: &[Hunk], line: u32) -> i64 {
    hunks
        .iter()
        .take_while(|h| h.after.start <= line)
        .map(Hunk::net)
        .sum()
}

fn shift(r: &Range<u32>, offset: i64) -> Range<u32> {
    let move_by = |x: u32| u32::try_from((i64::from(x) + offset).max(0)).unwrap_or(u32::MAX);
    move_by(r.start)..move_by(r.end)
}

/// Carries `rs` from a commit to its parent across `hunks` (git's
/// `range_set_map_across_diff`). Returns the set in the parent and the
/// indices of the touched hunks: the commit changed the lines when there is
/// at least one.
pub fn map_across(rs: &RangeSet, hunks: &[Hunk]) -> (RangeSet, Vec<usize>) {
    let touched = touched(hunks, rs);
    let targets: Vec<Range<u32>> = touched.iter().map(|&i| hunks[i].after.clone()).collect();
    let untouched = difference(rs.ranges(), &targets);
    let shifted = untouched
        .iter()
        .map(|r| shift(r, offset_at(hunks, r.start)));
    let parents = touched.iter().map(|&i| hunks[i].before.clone());
    (RangeSet::new(shifted.chain(parents)), touched)
}

/// Lines of the start revision, 1-based, sorted.
pub type Origin = Arc<[u32]>;

fn merge_origins<'a>(origins: impl IntoIterator<Item = &'a Origin>) -> Origin {
    let mut all: Vec<u32> = origins
        .into_iter()
        .flat_map(|o| o.iter().copied())
        .collect();
    all.sort_unstable();
    all.dedup();
    all.into()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Seg {
    lines: Range<u32>,
    origin: Origin,
}

/// Tracked lines of one file in one revision. Every line knows the lines of
/// the start revision it descends from: a line that only moved keeps its
/// origin; the old side of a touched hunk inherits the origins of the
/// tracked lines the hunk replaced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tracked {
    segs: Vec<Seg>,
}

/// A touched hunk of one mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touched {
    /// Index into the hunks given to [`Tracked::map`].
    pub hunk: usize,
    /// Lines of the start revision that the hunk touches.
    pub origin: Origin,
    /// The hunk only adds lines (its old side is empty).
    pub insertion: bool,
}

/// Result of [`Tracked::map`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapped {
    /// The lines in the parent.
    pub parent: Tracked,
    /// Touched hunks, in order. Empty when the commit did not change the
    /// tracked lines.
    pub touched: Vec<Touched>,
}

impl Mapped {
    /// Lines of the start revision touched by the commit, sorted.
    pub fn origin(&self) -> Vec<u32> {
        merge_origins(self.touched.iter().map(|t| &t.origin)).to_vec()
    }
}

impl Tracked {
    /// Lines `first..=last` (1-based) of the start revision, each its own
    /// origin.
    pub fn start(first: u32, last: u32) -> Self {
        let segs = (first..=last)
            .map(|line| Seg {
                lines: line - 1..line,
                origin: Arc::from([line].as_slice()),
            })
            .collect();
        Self { segs }
    }

    pub fn is_empty(&self) -> bool {
        self.segs.is_empty()
    }

    /// The tracked lines as a [`RangeSet`].
    pub fn range_set(&self) -> RangeSet {
        RangeSet::new(self.segs.iter().map(|s| s.lines.clone()))
    }

    /// Origins of the tracked lines, sorted.
    pub fn origin(&self) -> Vec<u32> {
        merge_origins(self.segs.iter().map(|s| &s.origin)).to_vec()
    }

    /// Builds a set from segments in any order: overlapping lines get the
    /// union of their origins; neighbours with the same origin are merged.
    fn from_segs(mut segs: Vec<Seg>) -> Self {
        segs.retain(|s| s.lines.start < s.lines.end);
        if segs.is_empty() {
            return Self::default();
        }
        let mut cuts: Vec<u32> = segs
            .iter()
            .flat_map(|s| [s.lines.start, s.lines.end])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        segs.sort_by_key(|s| (s.lines.start, s.lines.end));
        let mut out: Vec<Seg> = Vec::new();
        let mut first = 0;
        for w in cuts.windows(2) {
            let piece = w[0]..w[1];
            while first < segs.len() && segs[first].lines.end <= piece.start {
                first += 1;
            }
            let covering: Vec<&Origin> = segs[first..]
                .iter()
                .take_while(|s| s.lines.start <= piece.start)
                .filter(|s| s.lines.end >= piece.end)
                .map(|s| &s.origin)
                .collect();
            if covering.is_empty() {
                continue;
            }
            let origin = if covering.len() == 1 {
                covering[0].clone()
            } else {
                merge_origins(covering)
            };
            match out.last_mut() {
                Some(last) if last.lines.end == piece.start && last.origin == origin => {
                    last.lines.end = piece.end;
                }
                _ => out.push(Seg {
                    lines: piece,
                    origin,
                }),
            }
        }
        Self { segs: out }
    }

    /// Union of two sets of the same revision (git's `add_line_range`, when
    /// two children bring lines to one commit).
    pub fn union(&self, other: &Self) -> Self {
        Self::from_segs(self.segs.iter().chain(&other.segs).cloned().collect())
    }

    /// Origins of the tracked lines in `range`; for an empty range at `s`
    /// (a pure deletion), of lines `s - 1` and `s`.
    fn origin_of(&self, range: &Range<u32>) -> Origin {
        let probe = if range.start < range.end {
            range.clone()
        } else {
            range.start.saturating_sub(1)..range.start + 1
        };
        merge_origins(
            self.segs
                .iter()
                .filter(|s| overlaps(&s.lines, &probe))
                .map(|s| &s.origin),
        )
    }

    /// Carries the set from a commit to its parent across `hunks` (from the
    /// parent's version to the commit's). The lines are those of
    /// [`map_across`]; see the module documentation.
    pub fn map(&self, hunks: &[Hunk]) -> Mapped {
        let rs = self.range_set();
        let touched_idx = touched(hunks, &rs);
        let touched: Vec<Touched> = touched_idx
            .iter()
            .map(|&i| Touched {
                hunk: i,
                origin: self.origin_of(&hunks[i].after),
                insertion: hunks[i].before.is_empty(),
            })
            .collect();
        // Lines the commit takes the blame for are removed; a touched pure
        // deletion splits the set, as in git's `range_set_difference`.
        let mut cuts: Vec<Range<u32>> = touched_idx
            .iter()
            .map(|&i| hunks[i].after.clone())
            .collect();
        cuts.sort_by_key(|r| (r.start, r.end));
        let mut segs = Vec::new();
        for seg in &self.segs {
            for piece in difference(std::slice::from_ref(&seg.lines), &cuts) {
                segs.push(Seg {
                    lines: shift(&piece, offset_at(hunks, piece.start)),
                    origin: seg.origin.clone(),
                });
            }
        }
        for t in &touched {
            segs.push(Seg {
                lines: hunks[t.hunk].before.clone(),
                origin: t.origin.clone(),
            });
        }
        Mapped {
            parent: Self::from_segs(segs),
            touched,
        }
    }
}

#[cfg(test)]
// Range sets are written as lists of ranges; one range is the common case.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn h(before: Range<u32>, after: Range<u32>) -> Hunk {
        Hunk { before, after }
    }

    fn rs(ranges: &[Range<u32>]) -> RangeSet {
        RangeSet::new(ranges.iter().cloned())
    }

    #[test]
    fn hunks_are_zero_based_line_ranges() {
        let before = b"a\nb\nc\nd\n";
        let after = b"a\nB\nc\nd\ne\n";
        assert_eq!(
            hunks(before, after, LineDiff::Histogram),
            vec![h(1..2, 1..2), h(4..4, 4..5)]
        );
        assert_eq!(
            hunks(b"", b"x\ny\n", LineDiff::Histogram),
            vec![h(0..0, 0..2)]
        );
        assert_eq!(hunks(before, before, LineDiff::Histogram), vec![]);
    }

    #[test]
    fn an_inserted_function_is_one_hunk_in_both_modes() {
        // The inserted lines could be shown at 1..4, 2..5 or 3..6 (a slider);
        // both modes settle on the whole new function plus the blank line.
        let before = b"func a() {\n}\n\nfunc c() {\n}\n";
        let after = b"func a() {\n}\n\nfunc b() {\n}\n\nfunc c() {\n}\n";
        assert_eq!(
            hunks(before, after, LineDiff::Histogram),
            vec![h(3..3, 3..6)]
        );
        assert_eq!(hunks(before, after, LineDiff::Myers), vec![h(3..3, 3..6)]);
    }

    #[test]
    fn line_count_matches_git() {
        assert_eq!(line_count(b""), 0);
        assert_eq!(line_count(b"a"), 1);
        assert_eq!(line_count(b"a\n"), 1);
        assert_eq!(line_count(b"a\nb"), 2);
        assert_eq!(line_count(b"\n\n"), 2);
    }

    #[test]
    fn untouched_lines_move_by_the_hunks_above() {
        // 3 lines inserted above, 1 removed below: lines 10..12 of the commit
        // are 7..9 of the parent.
        let hunks = [h(2..2, 2..5), h(20..21, 22..22)];
        let (parent, touched) = map_across(&rs(&[10..12]), &hunks);
        assert_eq!(parent, rs(&[7..9]));
        assert!(touched.is_empty());
    }

    #[test]
    fn a_touched_hunk_brings_its_whole_old_side() {
        // Line 11 of the commit is the 2nd of a hunk that replaced parent
        // lines 10..20 with 10..13: the parent set is all of 10..20 plus the
        // untouched line 9.
        let hunks = [h(10..20, 10..13)];
        let (parent, touched) = map_across(&rs(&[9..12]), &hunks);
        assert_eq!(touched, vec![0]);
        assert_eq!(parent, rs(&[9..20]));
    }

    #[test]
    fn a_pure_insertion_ends_the_lines_it_added() {
        let hunks = [h(5..5, 5..8)];
        let (parent, touched) = map_across(&rs(&[5..8]), &hunks);
        assert_eq!(touched, vec![0]);
        assert!(parent.is_empty());
    }

    #[test]
    fn a_deletion_touches_only_strictly_inside_a_range() {
        // Two lines deleted between commit lines 4 and 5.
        let hunks = [h(4..6, 4..4)];
        assert_eq!(touched(&hunks, &rs(&[2..8])), vec![0]);
        assert!(touched(&hunks, &rs(&[4..8])).is_empty(), "at the start");
        assert!(
            touched(&hunks, &rs(&[2..4])).is_empty(),
            "right after the end"
        );
        let (parent, _) = map_across(&rs(&[2..8]), &hunks);
        assert_eq!(parent, rs(&[2..10]));
        let (parent, _) = map_across(&rs(&[4..8]), &hunks);
        assert_eq!(parent, rs(&[6..10]));
    }

    #[test]
    fn a_hunk_from_the_end_of_one_range_into_the_next_is_not_touched_as_in_git() {
        // Ranges 2..4 and 6..9; the hunk's new side 4..7 starts at the end of
        // the first range and covers lines 6 of the second. git's loop
        // compares it only with the first range.
        let hunks = [h(4..5, 4..7)];
        assert!(touched(&hunks, &rs(&[2..4, 6..9])).is_empty());
        let (parent, touched) = map_across(&rs(&[2..4, 6..9]), &hunks);
        assert!(touched.is_empty());
        assert_eq!(parent, rs(&[2..4, 4..7]));
    }

    #[test]
    fn tracked_lines_keep_their_origin() {
        // Requested lines 3..=5 (0-based 2..5). One line inserted above;
        // line 4 (0-based 3) rewritten together with two parent lines.
        let t = Tracked::start(3, 5);
        let hunks = [h(0..0, 0..1), h(2..5, 3..4)];
        let m = t.map(&hunks);
        assert_eq!(m.touched.len(), 1);
        assert_eq!(m.touched[0].hunk, 1);
        assert_eq!(&*m.touched[0].origin, &[4]);
        assert!(!m.touched[0].insertion);
        assert_eq!(m.origin(), vec![4]);
        // Commit line 0-based 2 (origin 3) is parent line 1; commit 4 (origin
        // 5) is parent 5; the old side 2..5 carries origin 4.
        assert_eq!(m.parent.range_set(), rs(&[1..6]));
        assert_eq!(m.parent.origin(), vec![3, 4, 5]);
        assert_eq!(&*m.parent.origin_of(&(1..2)), &[3]);
        assert_eq!(&*m.parent.origin_of(&(3..4)), &[4]);
        assert_eq!(&*m.parent.origin_of(&(5..6)), &[5]);
    }

    #[test]
    fn a_deletion_inside_the_set_is_attributed_to_its_neighbours() {
        let t = Tracked::start(1, 4);
        let hunks = [h(2..5, 2..2)];
        let m = t.map(&hunks);
        assert_eq!(m.origin(), vec![2, 3]);
        assert_eq!(m.parent.range_set(), rs(&[0..7]));
    }

    #[test]
    fn union_merges_origins_of_shared_lines() {
        let a = Tracked::start(1, 3);
        let b = Tracked::start(3, 5);
        let u = a.union(&b);
        assert_eq!(u.range_set(), rs(&[0..5]));
        assert_eq!(u.origin(), vec![1, 2, 3, 4, 5]);
        assert_eq!(&*u.origin_of(&(2..3)), &[3]);
    }

    /// SplitMix64, enough for a property test without a dependency.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }
        fn below(&mut self, n: u32) -> u32 {
            u32::try_from(self.next() % u64::from(n)).unwrap()
        }
    }

    /// Random file of `n` lines from a small alphabet, so diffs have hunks of
    /// every shape.
    fn random_file(rng: &mut Rng, n: u32) -> Vec<u8> {
        let mut out = Vec::new();
        for _ in 0..n {
            out.extend_from_slice(format!("l{}\n", rng.below(6)).as_bytes());
        }
        out
    }

    #[test]
    fn tracked_gives_the_same_lines_as_the_port_of_git() {
        let mut rng = Rng(20_261_129);
        for _ in 0..3000 {
            let n_parent = rng.below(30);
            let n_commit = rng.below(30) + 1;
            let parent = random_file(&mut rng, n_parent);
            let commit = random_file(&mut rng, n_commit);
            // A tracked set built from a few unions, so it has segments with
            // different origins and several ranges.
            let mut t = Tracked::default();
            for _ in 0..1 + rng.below(3) {
                let a = 1 + rng.below(n_commit);
                let b = a + rng.below(n_commit - a + 1);
                t = t.union(&Tracked::start(a, b));
            }
            for how in [LineDiff::Histogram, LineDiff::Myers] {
                let hunks = hunks(&parent, &commit, how);
                let (expected, expected_touched) = map_across(&t.range_set(), &hunks);
                let m = t.map(&hunks);
                assert_eq!(m.parent.range_set(), expected, "{hunks:?} {t:?}");
                assert_eq!(
                    m.touched.iter().map(|t| t.hunk).collect::<Vec<_>>(),
                    expected_touched
                );
                // Every line of the parent descends from requested lines.
                assert!(m.parent.segs.iter().all(|s| !s.origin.is_empty()));
            }
        }
    }
}
