//! Three-way line merge, split into chunks for an interactive merge tool.

use std::ops::Range;

use similar::{MergeResolution, TextMergeConfig};

use crate::textdiff::{ALGORITHM, split_lines};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Ours,
    Theirs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkKind {
    /// Neither side changed these lines.
    Unchanged,
    /// Only ours changed them.
    Ours,
    /// Only theirs changed them.
    Theirs,
    /// Both made the same change.
    Both,
    /// Both changed them differently.
    Conflict,
}

/// A region of the merge, as line ranges in each version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub kind: ChunkKind,
    pub base: Range<usize>,
    pub ours: Range<usize>,
    pub theirs: Range<usize>,
}

impl Chunk {
    pub fn range(&self, side: Side) -> Range<usize> {
        match side {
            Side::Ours => self.ours.clone(),
            Side::Theirs => self.theirs.clone(),
        }
    }

    /// Whether `side` changed this chunk relative to the base.
    pub fn changed_by(&self, side: Side) -> bool {
        match self.kind {
            ChunkKind::Unchanged => false,
            ChunkKind::Ours => side == Side::Ours,
            ChunkKind::Theirs => side == Side::Theirs,
            ChunkKind::Both | ChunkKind::Conflict => true,
        }
    }
}

/// The three versions of a file and how they line up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge3 {
    pub base: String,
    pub ours: String,
    pub theirs: String,
    pub chunks: Vec<Chunk>,
}

impl Merge3 {
    pub fn new(base: impl Into<String>, ours: impl Into<String>, theirs: impl Into<String>) -> Merge3 {
        let (base, ours, theirs) = (base.into(), ours.into(), theirs.into());
        let mut config = TextMergeConfig::new();
        config.algorithm(ALGORITHM);
        let merge = config.merge_lines(base.as_str(), ours.as_str(), theirs.as_str());
        let chunks = merge
            .regions()
            .iter()
            .map(|r| Chunk {
                kind: match r.resolution() {
                    MergeResolution::Unchanged => ChunkKind::Unchanged,
                    MergeResolution::Ours => ChunkKind::Ours,
                    MergeResolution::Theirs => ChunkKind::Theirs,
                    MergeResolution::Both => ChunkKind::Both,
                    _ => ChunkKind::Conflict,
                },
                base: r.base_range(),
                ours: r.ours_range(),
                theirs: r.theirs_range(),
            })
            .collect();
        Merge3 { base, ours, theirs, chunks }
    }

    pub fn base_lines(&self) -> Vec<&str> {
        split_lines(&self.base)
    }

    pub fn lines(&self, side: Side) -> Vec<&str> {
        split_lines(match side {
            Side::Ours => &self.ours,
            Side::Theirs => &self.theirs,
        })
    }

    pub fn conflict_count(&self) -> usize {
        self.chunks.iter().filter(|c| c.kind == ChunkKind::Conflict).count()
    }

    /// Chunks other than unchanged ones.
    pub fn change_count(&self) -> usize {
        self.chunks.iter().filter(|c| c.kind != ChunkKind::Unchanged).count()
    }

    /// The merged text with every non-conflicting change applied; conflicts keep the base lines.
    pub fn auto_merge(&self) -> String {
        let (base, ours, theirs) = (self.base_lines(), self.lines(Side::Ours), self.lines(Side::Theirs));
        let mut out = String::with_capacity(self.base.len().max(self.ours.len()));
        for c in &self.chunks {
            let lines = match c.kind {
                ChunkKind::Ours | ChunkKind::Both => &ours[c.ours.clone()],
                ChunkKind::Theirs => &theirs[c.theirs.clone()],
                ChunkKind::Unchanged | ChunkKind::Conflict => &base[c.base.clone()],
            };
            out.extend(lines.iter().copied());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ChunkKind::*;

    fn kinds(m: &Merge3) -> Vec<ChunkKind> {
        m.chunks.iter().map(|c| c.kind).collect()
    }

    #[test]
    fn non_overlapping_changes_merge_cleanly() {
        let m = Merge3::new("a\nb\nc\nd\ne\n", "A\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n");
        assert_eq!(kinds(&m), [Ours, Unchanged, Theirs]);
        assert_eq!(m.conflict_count(), 0);
        assert_eq!(m.change_count(), 2);
        assert_eq!(m.auto_merge(), "A\nb\nc\nd\nE\n");
        // the chunks cover every line of every version, in order
        for side in [Side::Ours, Side::Theirs] {
            let mut next = 0;
            for c in &m.chunks {
                assert_eq!(c.range(side).start, next);
                next = c.range(side).end;
            }
            assert_eq!(next, m.lines(side).len());
        }
    }

    #[test]
    fn identical_changes_are_both_and_overlaps_conflict() {
        let m = Merge3::new("a\nb\nc\n", "a\nX\nc\n", "a\nX\nc\n");
        assert_eq!(kinds(&m), [Unchanged, Both, Unchanged]);
        assert_eq!(m.auto_merge(), "a\nX\nc\n");

        let m = Merge3::new("a\nb\nc\n", "a\nX\nc\n", "a\nY\nc\n");
        assert_eq!(kinds(&m), [Unchanged, Conflict, Unchanged]);
        assert_eq!(m.conflict_count(), 1);
        let c = &m.chunks[1];
        assert_eq!((c.base.clone(), c.ours.clone(), c.theirs.clone()), (1..2, 1..2, 1..2));
        assert!(c.changed_by(Side::Ours) && c.changed_by(Side::Theirs));
        // conflicts keep the base text in the auto-merge
        assert_eq!(m.auto_merge(), "a\nb\nc\n");
    }

    #[test]
    fn insertions_at_the_same_place_conflict() {
        let m = Merge3::new("a\nc\n", "a\nb1\nc\n", "a\nb2\nc\n");
        assert_eq!(m.conflict_count(), 1);
        let c = m.chunks.iter().find(|c| c.kind == Conflict).unwrap();
        assert!(c.base.is_empty());
        assert_eq!((c.ours.clone(), c.theirs.clone()), (1..2, 1..2));
    }

    #[test]
    fn both_added_from_empty_base() {
        let m = Merge3::new("", "x\n", "y\n");
        assert_eq!(kinds(&m), [Conflict]);
        let m = Merge3::new("", "same\n", "same\n");
        assert_eq!(m.auto_merge(), "same\n");
    }

    #[test]
    fn line_endings_survive() {
        let m = Merge3::new("a\r\nb\r\nc", "A\r\nb\r\nc", "a\r\nb\r\nC");
        assert_eq!(m.auto_merge(), "A\r\nb\r\nC");
        let m = Merge3::new("a\nb\n", "a\nb\n", "a\nb");
        assert_eq!(m.auto_merge(), "a\nb");
    }

    /// Small deterministic generator, so the corpus is the same on every run.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }

    fn mutate(rng: &mut Rng, base: &[String]) -> Vec<String> {
        let mut v = base.to_vec();
        for _ in 0..rng.next(3) + 1 {
            let at = rng.next(v.len() as u64 + 1) as usize;
            match rng.next(3) {
                0 => v.insert(at, format!("new{}", rng.next(1000))),
                1 if at < v.len() => {
                    v.remove(at);
                }
                _ if at < v.len() => v[at] = format!("edit{}", rng.next(1000)),
                _ => {}
            }
        }
        v
    }

    #[test]
    fn clean_merges_match_git_merge_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let write = |name: &str, lines: &[String]| {
            let p = dir.path().join(name);
            std::fs::write(&p, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
            p
        };
        let mut rng = Rng(42);
        let (mut both_clean, mut compared) = (0, 0);
        for _ in 0..300 {
            let base: Vec<String> = (0..20).map(|i| format!("line{i} {}", rng.next(5))).collect();
            let (ours, theirs) = (mutate(&mut rng, &base), mutate(&mut rng, &base));
            let (b, o, t) = (write("base", &base), write("ours", &ours), write("theirs", &theirs));
            let out = std::process::Command::new("git").args(["merge-file", "-p"]).args([&o, &b, &t]).output().unwrap();
            let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap();
            let m = Merge3::new(read(&b), read(&o), read(&t));
            compared += 1;
            if out.status.code() == Some(0) && m.conflict_count() == 0 {
                both_clean += 1;
                assert_eq!(m.auto_merge(), String::from_utf8(out.stdout).unwrap(), "{base:?}\n{ours:?}\n{theirs:?}");
            }
        }
        // most generated cases are clean for both tools
        assert!(both_clean * 2 > compared, "only {both_clean} of {compared} clean");
    }
}
