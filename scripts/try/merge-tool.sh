#!/usr/bin/env bash
# A merge with conflicts, for the built-in three-way merge tool.
source "$(dirname "$0")/common.sh"
scenario merge-tool
new_repo app
cd app

write src/shapes.rs \
    'use std::fmt;' \
    '' \
    'pub struct Point {' \
    '    pub x: i32,' \
    '    pub y: i32,' \
    '}' \
    '' \
    'impl Point {' \
    '    pub fn new(x: i32, y: i32) -> Self {' \
    '        Point { x, y }' \
    '    }' \
    '' \
    '    pub fn len(&self) -> f64 {' \
    '        ((self.x * self.x + self.y * self.y) as f64).sqrt()' \
    '    }' \
    '}' \
    '' \
    'impl fmt::Display for Point {' \
    '    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {' \
    '        write!(f, "({}, {})", self.x, self.y)' \
    '    }' \
    '}' \
    '' \
    'pub fn origin() -> Point {' \
    '    Point::new(0, 0)' \
    '}'
write README.md '# Shapes' '' 'A tiny geometry library.' '' 'Version 1.0'
write NOTES.md 'Notes' '- nothing yet'
commit_all . "Initial version"

git checkout -q -b feature
sed -i 's/^use std::fmt;/use std::fmt;\nuse std::ops::Add;/' src/shapes.rs
sed -i 's|    pub fn len(&self) -> f64 {|    /// Distance from the origin.\n    pub fn length(\&self) -> f64 {|' src/shapes.rs
sed -i 's/write!(f, "({}, {})", self.x, self.y)/write!(f, "Point({}, {})", self.x, self.y)/' src/shapes.rs
sed -i 's/    Point::new(0, 0)/    Point::default()/' src/shapes.rs
sed -i 's/Version 1.0/Version 2.0-feature/' README.md
write NOTES.md 'Notes' '- feature branch notes'
commit_all . "Feature: rename len, Display prefix, Add import"

git checkout -q main
sed -i 's/^pub struct Point {/#[derive(Debug, Clone, Copy, PartialEq)]\npub struct Point {/' src/shapes.rs
sed -i 's|    pub fn len(&self) -> f64 {|    pub fn magnitude(\&self) -> f64 {|' src/shapes.rs
sed -i 's/write!(f, "({}, {})", self.x, self.y)/write!(f, "<{}, {}>", self.x, self.y)/' src/shapes.rs
sed -i 's/Version 1.0/Version 1.1/' README.md
commit_all . "Main: derive traits, rename len, angle brackets"

git merge -q feature >/dev/null 2>&1 || true
cd ..

notes <<'EOF2'
A merge of `feature` into `main` is in progress with two conflicted files:
src/shapes.rs (2 conflicts and 3 one-sided changes) and README.md (1 conflict).
NOTES.md merged cleanly.

Try:
  - The banner's "Resolve … in merge tool" button, or double-click a file under Conflicts
    in Changes, or its "Resolve…" button.
  - In the merge tool: » / « to take a side's change, ✕ to reject it; take both sides of a conflict
    (the order you click is the order they go in).
  - F7 / Shift+F7 for changes, Alt+F7 / Alt+Shift+F7 for conflicts; the arrow buttons do the same.
  - The magic wand "Apply non-conflicting"; Take all → everything from one side, or reset to base.
  - Type in the middle column; Ctrl+Z / Ctrl+Shift+Z.
  - "Save and mark resolved" (asks if something is undecided), then Continue in the banner.
  - Back with unsaved changes asks first. Right-click a conflicted file for the external merge tool.
EOF2
launch app
