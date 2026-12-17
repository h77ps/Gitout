#!/usr/bin/env bash
# A project with submodules in different states.
source "$(dirname "$0")/common.sh"
scenario submodules

lib() {
    new_repo "$1"
    write "$1/README.md" "# $1"
    commit_all "$1" "$1: first version"
}
lib inner
lib libA
git -C libA submodule add -q "$SCENARIO_DIR/inner" inner
commit_all libA "libA: add nested submodule inner"
lib libB
lib libC
write libC/CHANGELOG.md "libC 2.0"
commit_all libC "libC: second version"

new_repo upstream
write upstream/README.md '# Project with submodules'
commit_all upstream "Initial version"
git -C upstream submodule add -q "$SCENARIO_DIR/libA" deps/libA
git -C upstream submodule add -q "$SCENARIO_DIR/libB" deps/libB
git -C upstream submodule add -q "$SCENARIO_DIR/libC" deps/libC
git -C upstream -C deps/libC checkout -q HEAD~1
commit_all upstream "Add submodules libA, libB and libC (at its first version)"

# a fresh clone: libB and libC checked out, libA (with its nested submodule) not yet
git clone -q upstream app
git -C app submodule update -q --init deps/libB deps/libC
echo "local edit" >> app/deps/libB/README.md      # modified inside
git -C app/deps/libC checkout -q main              # at a different commit than recorded

notes <<'EOF2'
`app` is a clone whose submodules need attention:
  deps/libA  not cloned yet (and has its own nested submodule)
  deps/libB  has an uncommitted change inside it
  deps/libC  checked out at a newer commit than the project records

Try:
  - The toolbar "Submodules" button (amber outline = something needs attention):
    git submodule update --init --recursive. libA and libA/inner get cloned; libC goes back to the
    recorded commit. libB keeps its local edit (git does not throw it away).
  - Sidebar → Submodules: hover for details; right-click for Update (just that one), Open in new tab
    (or double-click), Copy URL/path, Remove… (deinit + git rm, staged; commit to record it).
  - The + on the section, or Repository → Add submodule…: try the URL of a folder under
    $TRY_DIR/submodules (for example inner); the path fills in from the name.
EOF2
launch app
