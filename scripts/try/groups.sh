#!/usr/bin/env bash
# Front-end, back-end and database changes, for change groups.
source "$(dirname "$0")/common.sh"
scenario groups
new_repo shop
cd shop

write web/index.html '<!doctype html>' '<title>Shop</title>' '<div id="app"></div>'
write web/app.ts 'export function start() {' '  console.log("shop");' '}'
write web/style.css 'body { margin: 0; }'
write server/src/main.rs 'fn main() {' '    println!("shop server");' '}'
write server/src/orders.rs 'pub fn total(prices: &[u32]) -> u32 {' '    prices.iter().sum()' '}'
write migrations/01_init.sql 'CREATE TABLE orders (id INTEGER PRIMARY KEY);'
write db/schema.sql 'CREATE TABLE orders (id INTEGER PRIMARY KEY);'
write README.md '# Shop'
write .gitout-groups \
    '# Gitout change groups: [Name], then path patterns (see Group > Edit rules)' \
    '[Front end]' 'web/' '*.css' \
    '[Back end]' 'server/**/*.rs' \
    '[DB]' 'migrations/' 'schema'
commit_all . "Initial version"

# changes in every part, some staged, some partly staged
sed -i 's/"shop"/"shop started"/' web/app.ts
write web/style.css 'body { margin: 0; font-family: sans-serif; }'
write web/cart.ts 'export const cart: string[] = [];'
sed -i 's/shop server/shop server v2/' server/src/main.rs
write server/src/orders.rs 'pub fn total(prices: &[u32]) -> u32 {' '    prices.iter().copied().sum()' '}'
git add server/src/orders.rs
write server/src/orders.rs 'pub fn total(prices: &[u32]) -> u32 {' '    // sum of all prices' '    prices.iter().copied().sum()' '}'
write migrations/02_customers.sql 'CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT);'
sed -i 's/PRIMARY KEY)/PRIMARY KEY, customer INTEGER)/' db/schema.sql
git add db/schema.sql
write README.md '# Shop' '' 'A small shop.'
write notes.txt 'release notes, not code'
cd ..

notes <<'EOF2'
Changes in a front end (web/), a back end (server/) and the database (migrations/, db/), plus a
README and notes.txt. The repository has a .gitout-groups file with rules for the three parts.

First: View > Settings > "Change groups" on. (Off, the Changes view is exactly as before.)

Try:
  - The files sort themselves into Front end, Back end and DB by the rules; README.md and notes.txt
    stay in "Unstaged, no group".
  - Ctrl+click README.md and notes.txt (or Shift+click for a range, Ctrl+A for all), then drag them
    onto a group's header, or use Group (top right) > New group from selection… and name it "Docs".
    The names you give are offered again later, in any repository.
  - Right-click a file > Move to group / Remove from group. Removing a rule-matched file keeps it out.
  - The wand button on a group with rules switches its rules off: only files added by hand stay. Add
    notes.txt to Front end by hand, then switch the wand off.
  - Click "Commit…" on a group (or pick it in the "Commit" box below), write a message, Commit:
    only that group's files go in, with their unstaged changes too. Check History, and that the rest
    is still as it was. Ctrl+Z undoes the commit and puts everything back.
  - Group > Edit rules… changes .gitout-groups; editing it in a terminal updates the view too.
  - A group made in the app stays when it is empty, until you delete it (right-click its header).
EOF2
launch shop
