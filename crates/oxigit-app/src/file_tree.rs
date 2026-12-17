//! Groups a flat list of repository paths into a directory tree for display.

/// One node of a file tree. Files refer to their input by index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Dir {
        /// Display name: one or more path segments joined by `/` (single-child chains are compacted).
        name: String,
        /// Full path of the directory, without a trailing slash.
        path: String,
        children: Vec<Node>,
        /// Indices of every file below this directory, in input order.
        files: Vec<usize>,
    },
    File {
        /// Index into the input list.
        index: usize,
        /// Last path segment.
        name: String,
    },
}

/// Builds a tree from `paths`. Directories come before files at each level, both sorted by name.
/// A directory whose only child is another directory is merged with it (`src/app` instead of `src` > `app`).
pub fn build<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<Node> {
    let mut root = Vec::new();
    for (index, path) in paths.into_iter().enumerate() {
        insert(&mut root, "", path, index);
    }
    finish(root)
}

fn insert(level: &mut Vec<Node>, prefix: &str, rest: &str, index: usize) {
    match rest.split_once('/') {
        None => level.push(Node::File { index, name: rest.to_string() }),
        Some((dir, rest)) => {
            let path = if prefix.is_empty() { dir.to_string() } else { format!("{prefix}/{dir}") };
            let pos = level.iter().position(|n| matches!(n, Node::Dir { name, .. } if name == dir));
            let pos = pos.unwrap_or_else(|| {
                level.push(Node::Dir {
                    name: dir.to_string(),
                    path: path.clone(),
                    children: Vec::new(),
                    files: Vec::new(),
                });
                level.len() - 1
            });
            if let Node::Dir { children, files, .. } = &mut level[pos] {
                files.push(index);
                insert(children, &path, rest, index);
            }
        }
    }
}

fn finish(level: Vec<Node>) -> Vec<Node> {
    let mut level: Vec<Node> = level
        .into_iter()
        .map(|n| match n {
            Node::Dir { name, path, children, files } => {
                let mut children = finish(children);
                if children.len() == 1 && matches!(children[0], Node::Dir { .. }) {
                    let Some(Node::Dir { name: child, path, children: grand, .. }) = children.pop() else {
                        unreachable!()
                    };
                    Node::Dir { name: format!("{name}/{child}"), path, children: grand, files }
                } else {
                    Node::Dir { name, path, children, files }
                }
            }
            file => file,
        })
        .collect();
    level.sort_by(|a, b| match (a, b) {
        (Node::Dir { .. }, Node::File { .. }) => std::cmp::Ordering::Less,
        (Node::File { .. }, Node::Dir { .. }) => std::cmp::Ordering::Greater,
        (Node::Dir { name: x, .. }, Node::Dir { name: y, .. })
        | (Node::File { name: x, .. }, Node::File { name: y, .. }) => x.cmp(y),
    });
    level
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(index: usize, name: &str) -> Node {
        Node::File { index, name: name.into() }
    }

    fn dir(name: &str, path: &str, files: &[usize], children: Vec<Node>) -> Node {
        Node::Dir { name: name.into(), path: path.into(), children, files: files.to_vec() }
    }

    #[test]
    fn flat_files_stay_at_root_sorted() {
        assert_eq!(build(["b.rs", "a.rs"]), vec![file(1, "a.rs"), file(0, "b.rs")]);
    }

    #[test]
    fn groups_by_directory_dirs_first() {
        let tree = build(["README.md", "src/main.rs", "src/lib.rs", "docs/a.md"]);
        assert_eq!(
            tree,
            vec![
                dir("docs", "docs", &[3], vec![file(3, "a.md")]),
                dir("src", "src", &[1, 2], vec![file(2, "lib.rs"), file(1, "main.rs")]),
                file(0, "README.md"),
            ]
        );
    }

    #[test]
    fn compacts_single_child_directory_chains() {
        let tree = build(["crates/app/src/main.rs", "crates/app/src/views/a.rs"]);
        assert_eq!(
            tree,
            vec![dir(
                "crates/app/src",
                "crates/app/src",
                &[0, 1],
                vec![dir("views", "crates/app/src/views", &[1], vec![file(1, "a.rs")]), file(0, "main.rs")]
            )]
        );
    }

    #[test]
    fn does_not_compact_a_directory_that_also_has_files() {
        let tree = build(["a/x.rs", "a/b/y.rs"]);
        assert_eq!(
            tree,
            vec![dir("a", "a", &[0, 1], vec![dir("b", "a/b", &[1], vec![file(1, "y.rs")]), file(0, "x.rs")])]
        );
    }

    #[test]
    fn empty_input() {
        assert!(build([]).is_empty());
    }
}
