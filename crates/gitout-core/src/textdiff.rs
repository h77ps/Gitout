//! Whole-file, line-based diffs for side-by-side display.

use std::ops::Range;

use similar::{Algorithm, DiffOp, capture_diff_slices};

/// Algorithm used for every line diff and merge.
pub const ALGORITHM: Algorithm = Algorithm::Histogram;

/// Splits text into lines that keep their terminators, so joining them gives the text back
/// unchanged (CRLF and a missing final newline included).
pub fn split_lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// A line without its terminator, for display.
pub fn display_line(line: &str) -> &str {
    let l = line.strip_suffix('\n').unwrap_or(line);
    l.strip_suffix('\r').unwrap_or(l)
}

/// Line comparison key: exact, or with all whitespace removed.
fn key(line: &str, ignore_whitespace: bool) -> String {
    if ignore_whitespace {
        line.chars().filter(|c| !c.is_whitespace()).collect()
    } else {
        display_line(line).to_string()
    }
}

/// Line-level diff ops between two line lists. Line terminators are ignored, so a missing
/// final newline does not show as a change of the last line.
pub fn line_ops(old: &[&str], new: &[&str], ignore_whitespace: bool) -> Vec<DiffOp> {
    let o: Vec<String> = old.iter().map(|l| key(l, ignore_whitespace)).collect();
    let n: Vec<String> = new.iter().map(|l| key(l, ignore_whitespace)).collect();
    capture_diff_slices(ALGORITHM, &o, &n)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Same,
    /// A line on both sides that differs.
    Changed,
    /// Only on the new side (the old side is a filler).
    Added,
    /// Only on the old side (the new side is a filler).
    Removed,
}

/// One aligned row of a side-by-side diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    /// Line index on each side; `None` for a filler.
    pub old: Option<usize>,
    pub new: Option<usize>,
    /// Index into [`SideBySide::changes`] for rows that belong to a change.
    pub change: Option<usize>,
    /// Byte ranges (within the displayed line) that differ, for `Changed` rows.
    pub old_words: Vec<Range<usize>>,
    pub new_words: Vec<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SideBySide {
    pub rows: Vec<Row>,
    /// Row ranges of each change, in order.
    pub changes: Vec<Range<usize>>,
}

/// Aligns two texts for side-by-side display. Replaced blocks pair their lines one by one,
/// then fill the shorter side.
pub fn side_by_side(old: &str, new: &str, ignore_whitespace: bool) -> SideBySide {
    let (o, n) = (split_lines(old), split_lines(new));
    let mut out = SideBySide::default();
    for op in line_ops(&o, &n, ignore_whitespace) {
        match op {
            DiffOp::Equal { old_index, new_index, len } => {
                for i in 0..len {
                    out.rows.push(Row {
                        kind: RowKind::Same,
                        old: Some(old_index + i),
                        new: Some(new_index + i),
                        change: None,
                        old_words: vec![],
                        new_words: vec![],
                    });
                }
            }
            DiffOp::Delete { old_index, old_len, .. } => {
                push_change(&mut out, &o, &n, old_index..old_index + old_len, 0..0)
            }
            DiffOp::Insert { new_index, new_len, .. } => {
                push_change(&mut out, &o, &n, 0..0, new_index..new_index + new_len)
            }
            DiffOp::Replace { old_index, old_len, new_index, new_len } => {
                push_change(&mut out, &o, &n, old_index..old_index + old_len, new_index..new_index + new_len)
            }
        }
    }
    out
}

fn push_change(out: &mut SideBySide, o: &[&str], n: &[&str], old: Range<usize>, new: Range<usize>) {
    let change = out.changes.len();
    let start = out.rows.len();
    let mut row = |a: Option<usize>, b: Option<usize>| {
        let (kind, old_words, new_words) = match (a, b) {
            (Some(a), Some(b)) => {
                let (ow, nw) = word_diff(display_line(o[a]), display_line(n[b]));
                (RowKind::Changed, ow, nw)
            }
            (Some(_), None) => (RowKind::Removed, vec![], vec![]),
            _ => (RowKind::Added, vec![], vec![]),
        };
        out.rows.push(Row { kind, old: a, new: b, change: Some(change), old_words, new_words });
    };
    for (a, b) in align_block(&o[old.clone()], &n[new.clone()]) {
        row(a.map(|a| old.start + a), b.map(|b| new.start + b));
    }
    out.changes.push(start..out.rows.len());
}

/// Rows for a replaced block: similar lines side by side, the rest with a filler opposite.
/// Indices are relative to the block.
pub fn align_block(old: &[&str], new: &[&str]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut rows = Vec::with_capacity(old.len().max(new.len()));
    let (mut i, mut j) = (0, 0);
    for (a, b) in pair_lines(old, new, 0..old.len(), 0..new.len()) {
        rows.extend((i..a).map(|a| (Some(a), None)));
        rows.extend((j..b).map(|b| (None, Some(b))));
        rows.push((Some(a), Some(b)));
        (i, j) = (a + 1, b + 1);
    }
    rows.extend((i..old.len()).map(|a| (Some(a), None)));
    rows.extend((j..new.len()).map(|b| (None, Some(b))));
    rows
}

/// Lines at least this similar are shown next to each other.
const PAIR_THRESHOLD: f32 = 0.4;
/// Bigger blocks pair lines by position (the alignment is quadratic).
const MAX_PAIRING: usize = 150;

/// Pairs lines of a replaced block, in order. Blocks of different sizes maximise total similarity.
fn pair_lines(o: &[&str], n: &[&str], old: Range<usize>, new: Range<usize>) -> Vec<(usize, usize)> {
    let (h, w) = (old.len(), new.len());
    if h == 0 || w == 0 {
        return vec![];
    }
    // same size: almost always an in-place edit; very large: too costly to align
    if h == w || h > MAX_PAIRING || w > MAX_PAIRING {
        return old.zip(new).collect();
    }
    let sim: Vec<Vec<f32>> = old
        .clone()
        .map(|a| new.clone().map(|b| similarity(display_line(o[a]), display_line(n[b]))).collect())
        .collect();
    // best[i][j]: best total for the first i old and j new lines
    let mut best = vec![vec![0f32; w + 1]; h + 1];
    for i in 1..=h {
        for j in 1..=w {
            let s = sim[i - 1][j - 1];
            let diag = if s >= PAIR_THRESHOLD { best[i - 1][j - 1] + s } else { f32::MIN };
            best[i][j] = best[i - 1][j].max(best[i][j - 1]).max(diag);
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (h, w);
    while i > 0 && j > 0 {
        let s = sim[i - 1][j - 1];
        if s >= PAIR_THRESHOLD && best[i][j] == best[i - 1][j - 1] + s {
            pairs.push((old.start + i - 1, new.start + j - 1));
            i -= 1;
            j -= 1;
        } else if best[i][j] == best[i - 1][j] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    pairs.reverse();
    if pairs.is_empty() {
        // nothing alike: keep the block compact by pairing in order
        return old.zip(new).collect();
    }
    pairs
}

/// How alike two lines are, from 0 to 1, comparing words and ignoring indentation.
pub fn similarity(a: &str, b: &str) -> f32 {
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let (ta, tb) = (tokens(a), tokens(b));
    let common: usize = capture_diff_slices(Algorithm::Myers, &ta, &tb)
        .into_iter()
        .map(|op| match op {
            DiffOp::Equal { old_index, len, .. } => ta[old_index..old_index + len].iter().map(|t| t.len()).sum(),
            _ => 0,
        })
        .sum();
    2.0 * common as f32 / (a.len() + b.len()) as f32
}

/// Splits a line into words, runs of whitespace, and single punctuation characters.
fn tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let mut prev: Option<u8> = None;
    for (i, c) in s.char_indices() {
        let k = class(c);
        if let Some(p) = prev
            && (p != k || k == 2)
        {
            out.push(&s[start..i]);
            start = i;
        }
        prev = Some(k);
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Narrows two replaced pieces of text to the characters that differ, by dropping the characters
/// they start and end with in common, when those are at least half of the shorter piece (so `count`
/// to `counter` marks `er`, while `alpha` to `omega` stays marked whole). Returns the narrowed
/// ranges and how many bytes were dropped from the old piece.
fn trim_common(old: &str, o: Range<usize>, new: &str, n: Range<usize>) -> (Range<usize>, Range<usize>, usize) {
    let (a, b) = (&old[o.clone()], &new[n.clone()]);
    let prefix: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let (ra, rb) = (&a[prefix..], &b[prefix..]);
    let suffix: usize =
        ra.chars().rev().zip(rb.chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let shorter = a.chars().count().min(b.chars().count());
    let common = a[..prefix].chars().count() + ra[ra.len() - suffix..].chars().count();
    if common == 0 || common * 2 < shorter {
        return (o, n, 0);
    }
    (o.start + prefix..o.end - suffix, n.start + prefix..n.end - suffix, prefix + suffix)
}

/// Byte ranges that differ between two lines, merged where adjacent. Lines that share almost
/// nothing get no word highlights (the whole line is already marked).
pub fn word_diff(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (a, b) = (tokens(old), tokens(new));
    let ops = capture_diff_slices(Algorithm::Myers, &a, &b);
    let offsets = |t: &[&str]| {
        let mut v = Vec::with_capacity(t.len() + 1);
        let mut pos = 0;
        v.push(0);
        for s in t {
            pos += s.len();
            v.push(pos);
        }
        v
    };
    let (oa, ob) = (offsets(&a), offsets(&b));
    let (mut ro, mut rn) = (Vec::new(), Vec::new());
    let mut same = 0usize;
    let push = |v: &mut Vec<Range<usize>>, r: Range<usize>| {
        if r.is_empty() {
            return;
        }
        match v.last_mut() {
            Some(last) if last.end == r.start => last.end = r.end,
            _ => v.push(r),
        }
    };
    for op in ops {
        match op {
            DiffOp::Equal { old_index, len, .. } => same += oa[old_index + len] - oa[old_index],
            DiffOp::Delete { old_index, old_len, .. } => push(&mut ro, oa[old_index]..oa[old_index + old_len]),
            DiffOp::Insert { new_index, new_len, .. } => push(&mut rn, ob[new_index]..ob[new_index + new_len]),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => {
                let (o, n) = (oa[old_index]..oa[old_index + old_len], ob[new_index]..ob[new_index + new_len]);
                let (o, n, kept) = trim_common(old, o, new, n);
                same += kept;
                push(&mut ro, o);
                push(&mut rn, n);
            }
        }
    }
    let longest = old.len().max(new.len());
    if longest > 0 && same * 4 < longest {
        return (vec![], vec![]);
    }
    (ro, rn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_round_trip_with_their_terminators() {
        for text in ["", "a", "a\n", "a\r\nb\r\n", "a\nb", "\n\n"] {
            assert_eq!(split_lines(text).concat(), text);
        }
        assert_eq!(split_lines("a\r\nb"), ["a\r\n", "b"]);
        assert_eq!(display_line("x\r\n"), "x");
        assert_eq!(display_line("x"), "x");
    }

    fn kinds(s: &SideBySide) -> String {
        s.rows
            .iter()
            .map(|r| match r.kind {
                RowKind::Same => '=',
                RowKind::Changed => '~',
                RowKind::Added => '+',
                RowKind::Removed => '-',
            })
            .collect()
    }

    #[test]
    fn rows_align_changes_with_fillers() {
        let s = side_by_side("a\nb\nc\nd\n", "a\nB\nc\nx\ny\nd\n", false);
        assert_eq!(kinds(&s), "=~=++=");
        assert_eq!(s.changes, [1..2, 3..5]);
        assert_eq!((s.rows[3].old, s.rows[3].new), (None, Some(3)));
        assert_eq!(s.rows[1].change, Some(0));
        assert_eq!(s.rows[4].change, Some(1));

        let s = side_by_side("a\nb\nc\n", "a\nX\n", false);
        assert_eq!(kinds(&s), "=~-");
        assert_eq!(s.changes.len(), 1);
        assert_eq!((s.rows[2].old, s.rows[2].new), (Some(2), None));
    }

    #[test]
    fn line_endings_and_whitespace_options() {
        assert_eq!(kinds(&side_by_side("a\r\nb\r\n", "a\nb", false)), "==");
        assert_eq!(kinds(&side_by_side("f(a, b)\n", "f(a,  b)\n", false)), "~");
        assert_eq!(kinds(&side_by_side("f(a, b)\n", "f(a,  b)\n", true)), "=");
        assert!(side_by_side("", "", false).rows.is_empty());
        assert_eq!(kinds(&side_by_side("", "x\n", false)), "+");
    }

    #[test]
    fn replaced_lines_pair_with_the_most_similar_line() {
        let old = "a\nprintln!(\"total: {}\", n);\nz\n";
        let new = "a\nlet total: usize = sum();\nlet avg = 2;\nprintln!(\"total: {total}\", n);\nz\n";
        let s = side_by_side(old, new, false);
        assert_eq!(kinds(&s), "=++~=");
        assert_eq!((s.rows[3].old, s.rows[3].new), (Some(1), Some(3)));
        assert_eq!(s.changes, vec![1..4], "still one change");

        // nothing similar: lines pair in order
        let s = side_by_side("a\nxxxx yyyy\nz\n", "a\n1234\n5678\nz\n", false);
        assert_eq!(kinds(&s), "=~+=");
        // indentation alone does not make lines different
        assert!(similarity("    foo(bar);", "foo(bar);") > 0.9);
    }

    #[test]
    fn words_that_changed_are_marked() {
        // a word mostly the same: only the characters that differ
        let (o, n) = word_diff("let total = price * count;", "let total = price * amount;");
        assert_eq!(&"let total = price * count;"[o[0].clone()], "c");
        assert_eq!(&"let total = price * amount;"[n[0].clone()], "am");
        assert_eq!((o.len(), n.len()), (1, 1));
        let (o, n) = word_diff("let n = count + 1;", "let n = counter + 1;");
        assert!(o.is_empty());
        assert_eq!(&"let n = counter + 1;"[n[0].clone()], "er");
        let (o, n) = word_diff("let x = 10;", "let x = 12;");
        assert_eq!((&"let x = 10;"[o[0].clone()], &"let x = 12;"[n[0].clone()]), ("0", "2"));
        // a word with little in common is marked whole
        let (o, n) = word_diff("let x = alpha;", "let x = omega;");
        assert_eq!((&"let x = alpha;"[o[0].clone()], &"let x = omega;"[n[0].clone()]), ("alpha", "omega"));

        let (o, n) = word_diff("foo(bar)", "foo(bar, baz)");
        assert!(o.is_empty());
        assert_eq!(&"foo(bar, baz)"[n[0].clone()], ", baz");

        // nothing in common: no word marks
        assert_eq!(word_diff("alpha beta", "1234567890"), (vec![], vec![]));
        // multi-byte text stays on char boundaries
        let (o, n) = word_diff("naïve café", "naïve cafés");
        assert!(o.is_empty());
        assert_eq!(&"naïve cafés"[n[0].clone()], "s");
        let (o, n) = word_diff("ça été", "ça étè");
        assert_eq!((&"ça été"[o[0].clone()], &"ça étè"[n[0].clone()]), ("é", "è"));
    }
}
