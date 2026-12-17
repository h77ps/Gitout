#!/usr/bin/env bash
# Changes with long lines, for the diff panes and the side-by-side diff tool.
source "$(dirname "$0")/common.sh"
scenario diff
new_repo app
cd app

long='    let message = format!("{} {} {}", "this is a deliberately long string literal that goes on and on, this is a deliberately long string literal that goes on and on, this is a deliberately long string literal that goes on and on", first_value, second_value); // END_OF_LINE'
write src/main.rs \
    'use std::collections::HashMap;' \
    '' \
    '/// Counts words in a text.' \
    'fn count_words(text: &str) -> HashMap<String, usize> {' \
    '    let mut counts = HashMap::new();' \
    '    for word in text.split_whitespace() {' \
    '        *counts.entry(word.to_string()).or_insert(0) += 1;' \
    '    }' \
    '    counts' \
    '}' \
    '' \
    'fn main() {' \
    '    let text = "the quick brown fox jumps over the lazy dog";' \
    '    let counts = count_words(text);' \
    '    println!("total: {}", counts.len());' \
    '}'
write src/config.rs 'pub const NAME: &str = "demo";' 'pub const RETRIES: u32 = 3;'
for i in $(seq 1 40); do echo "line $i of a longer file"; done > data.txt
commit_all . "Initial version"
sed -i 's/HashMap/BTreeMap/g; s/to_string()/to_lowercase()/; s/"the quick/"The quick/' src/main.rs
commit_all . "Use BTreeMap and lower-case words"

# unstaged: word-level edits, a long line, a tab
sed -i 's/in a text\./in a text, ignoring case./' src/main.rs
sed -i "s|    println!(\"total: {}\", counts.len());|$long\n\tprintln!(\"distinct: {}\", counts.len());|" src/main.rs
sed -i 's/line 20 of/LINE 20 OF/; s/line 33 of/line 33 (edited) of/' data.txt
# staged: another file with long lines
write src/config.rs 'pub const NAME: &str = "demo";' 'pub const RETRIES: u32 = 5;' \
    "pub const HELP: &str = \"usage: demo [--retries N] [--name NAME] [--verbose] [--quiet] [--color always|never|auto] [--config FILE] [--log-level trace|debug|info|warn|error] [--timeout SECONDS]\";"
git add src/config.rs
write untracked.txt 'a new file that is not tracked yet'
cd ..

notes <<'EOF2'
Changes: src/main.rs and data.txt are modified (unstaged), src/config.rs is staged, untracked.txt is new.
Both src files have lines much longer than the pane.

Try:
  - Click a file: the diff pane on the right. The icons at its top right switch side by side / unified
    and turn wrapping of long lines on or off (saved in settings).
  - Without wrapping, scroll sideways to see the end of the long lines (END_OF_LINE): the scrollbar at
    the bottom, Shift+wheel or a trackpad.
  - Unified: click lines to select them, then stage / discard just those; hunk buttons on hunk headers.
  - Right-click a file → "Open in diff tool": both whole files side by side, word changes highlighted,
    F7 / Shift+F7 between changes, "Ignore whitespace", "Wrap lines". Back returns.
  - History: pick a commit, then a file; right-click for "Open in diff tool" there too.
EOF2
launch app
