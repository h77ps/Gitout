//! Commit-graph lane assignment for rendering history.
//!
//! Each commit row has a node in some column and a set of line segments:
//! * `Upper`: from the top edge at column `from` to the node (column `to`) at mid-height,
//! * `Lower`: from the node (column `from`) at mid-height to the bottom edge at column `to`,
//! * `Full`: a lane passing straight through column `from`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment {
    Upper,
    Lower,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphLine {
    pub segment: Segment,
    pub from: usize,
    pub to: usize,
    pub color: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphRow {
    pub node_col: usize,
    pub node_color: usize,
    pub lines: Vec<GraphLine>,
}

impl GraphRow {
    /// Number of columns this row occupies.
    pub fn width(&self) -> usize {
        self.lines.iter().map(|l| l.from.max(l.to)).chain(std::iter::once(self.node_col)).max().unwrap_or(0) + 1
    }
}

/// Computes graph rows for commits given newest-first in topological order.
pub fn compute<'a, I>(commits: I) -> Vec<GraphRow>
where
    I: IntoIterator<Item = (&'a str, &'a [String])>,
{
    // lane i expects commit `lanes[i]`
    let mut lanes: Vec<Option<String>> = Vec::new();
    let mut colors: Vec<usize> = Vec::new();
    let mut next_color = 0usize;
    let mut rows = Vec::new();

    let mut alloc = |lanes: &mut Vec<Option<String>>, colors: &mut Vec<usize>, id: String| -> usize {
        let c = next_color;
        next_color += 1;
        if let Some(i) = lanes.iter().position(Option::is_none) {
            lanes[i] = Some(id);
            colors[i] = c;
            i
        } else {
            lanes.push(Some(id));
            colors.push(c);
            lanes.len() - 1
        }
    };

    for (id, parents) in commits {
        let mut lines = Vec::new();
        let expecting: Vec<usize> =
            lanes.iter().enumerate().filter(|(_, l)| l.as_deref() == Some(id)).map(|(i, _)| i).collect();

        let col = match expecting.first() {
            Some(&c) => c,
            None => alloc(&mut lanes, &mut colors, id.to_string()),
        };
        let node_color = colors[col];

        for (i, lane) in lanes.iter().enumerate() {
            match lane {
                Some(l) if l == id && expecting.contains(&i) => {
                    lines.push(GraphLine { segment: Segment::Upper, from: i, to: col, color: colors[i] })
                }
                Some(_) if i != col => {
                    lines.push(GraphLine { segment: Segment::Full, from: i, to: i, color: colors[i] })
                }
                Some(_) => {}
                None => {}
            }
        }
        for &i in expecting.iter().skip(1) {
            lanes[i] = None;
        }

        match parents.split_first() {
            None => lanes[col] = None,
            Some((first, rest)) => {
                lanes[col] = Some(first.clone());
                lines.push(GraphLine { segment: Segment::Lower, from: col, to: col, color: node_color });
                for p in rest {
                    let target = match lanes.iter().position(|l| l.as_deref() == Some(p.as_str())) {
                        Some(j) => j,
                        None => alloc(&mut lanes, &mut colors, p.clone()),
                    };
                    lines.push(GraphLine { segment: Segment::Lower, from: col, to: target, color: colors[target] });
                }
            }
        }
        // Lanes that pass through also continue below the node.
        // (Full segments already cover the entire row height.)

        while matches!(lanes.last(), Some(None)) {
            lanes.pop();
            colors.pop();
        }
        rows.push(GraphRow { node_col: col, node_color, lines });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(spec: &[(&str, &[&str])]) -> Vec<GraphRow> {
        let owned: Vec<(String, Vec<String>)> =
            spec.iter().map(|(id, ps)| (id.to_string(), ps.iter().map(|p| p.to_string()).collect())).collect();
        compute(owned.iter().map(|(id, ps)| (id.as_str(), ps.as_slice())))
    }

    fn segs(row: &GraphRow, seg: Segment) -> Vec<(usize, usize)> {
        let mut v: Vec<_> = row.lines.iter().filter(|l| l.segment == seg).map(|l| (l.from, l.to)).collect();
        v.sort();
        v
    }

    #[test]
    fn linear_history_is_single_lane() {
        let rows = run(&[("c", &["b"]), ("b", &["a"]), ("a", &[])]);
        assert!(rows.iter().all(|r| r.node_col == 0 && r.width() == 1));
        assert_eq!(segs(&rows[0], Segment::Upper), vec![]);
        assert_eq!(segs(&rows[0], Segment::Lower), vec![(0, 0)]);
        assert_eq!(segs(&rows[1], Segment::Upper), vec![(0, 0)]);
        assert_eq!(segs(&rows[2], Segment::Lower), vec![]);
        assert!(rows.iter().all(|r| r.node_color == rows[0].node_color));
    }

    #[test]
    fn branch_and_merge() {
        // m merges a (first parent) and b, both from r
        let rows = run(&[("m", &["a", "b"]), ("a", &["r"]), ("b", &["r"]), ("r", &[])]);
        assert_eq!(rows[0].node_col, 0);
        assert_eq!(segs(&rows[0], Segment::Lower), vec![(0, 0), (0, 1)]);
        assert_eq!(rows[1].node_col, 0);
        assert_eq!(segs(&rows[1], Segment::Full), vec![(1, 1)]);
        assert_eq!(rows[2].node_col, 1);
        assert_eq!(segs(&rows[2], Segment::Full), vec![(0, 0)]);
        // b's parent r is already expected... by lane 0? no: lane 0 expects r after a.
        assert_eq!(segs(&rows[2], Segment::Lower), vec![(1, 1)]);
        // both lanes converge into r
        assert_eq!(rows[3].node_col, 0);
        assert_eq!(segs(&rows[3], Segment::Upper), vec![(0, 0), (1, 0)]);
        assert_ne!(rows[2].node_color, rows[1].node_color);
    }

    #[test]
    fn second_parent_joins_existing_lane() {
        // x has parents y and z, where z is already expected by another lane.
        let rows = run(&[("t", &["z"]), ("x", &["y", "z"]), ("y", &["z"]), ("z", &[])]);
        assert_eq!(rows[1].node_col, 1);
        assert_eq!(segs(&rows[1], Segment::Lower), vec![(1, 0), (1, 1)]);
        assert_eq!(rows[3].width(), 2);
        assert_eq!(segs(&rows[3], Segment::Upper), vec![(0, 0), (1, 0)]);
    }

    #[test]
    fn octopus_merge_uses_three_lanes() {
        let rows = run(&[("m", &["a", "b", "c"]), ("a", &["r"]), ("b", &["r"]), ("c", &["r"]), ("r", &[])]);
        assert_eq!(segs(&rows[0], Segment::Lower), vec![(0, 0), (0, 1), (0, 2)]);
        assert_eq!(rows[3].node_col, 2);
        assert_eq!(segs(&rows[4], Segment::Upper), vec![(0, 0), (1, 0), (2, 0)]);
        assert_eq!(rows[0].width(), 3);
    }

    #[test]
    fn freed_lanes_are_reused_and_trimmed() {
        // two independent tips, then a third tip after one root finished
        let rows = run(&[("a", &[]), ("b", &["c"]), ("d", &[]), ("c", &[])]);
        assert_eq!(rows[0].node_col, 0);
        assert_eq!(rows[1].node_col, 0); // lane 0 was freed and trimmed
        assert_eq!(rows[2].node_col, 1);
        assert_eq!(rows[3].node_col, 0);
        assert_eq!(rows[3].width(), 1);
    }

    #[test]
    fn parents_outside_loaded_range_just_continue() {
        let rows = run(&[("b", &["a"])]);
        assert_eq!(segs(&rows[0], Segment::Lower), vec![(0, 0)]);
    }
}
