#!/usr/bin/env bash
# Branches, favorites, worktrees from remote branches, editor, commands panel.
source "$(dirname "$0")/common.sh"
scenario branches
git init -q --bare -b main remote.git
git clone -q remote.git app 2>/dev/null
write app/README.md '# Branch playground'
commit_all app "Initial version"
git -C app push -q -u origin main
for b in alpha beta gamma release/1.0 topic-with-a-really-quite-long-branch-name; do
    git -C app checkout -q -b "$b" main
    write "app/$b.txt" "work on $b"
    commit_all app "Work on $b"
done
git -C app push -q origin alpha release/1.0
git -C app checkout -q main
# a branch that exists only on the remote
git clone -q remote.git other 2>/dev/null
git -C other checkout -q -b remote-only-feature
write other/remote.txt 'from the remote'
commit_all other "Remote-only feature"
git -C other push -q -u origin remote-only-feature
git -C app fetch -q
git -C app worktree add -q ../app-hotfix -b hotfix

notes <<'EOF2'
`app` has several local branches, a remote with remote-only-feature that was never checked out,
and a worktree app-hotfix.

Try:
  - Sidebar branches: the current branch is on top. Right-click → Add to favorites: favorites sit
    right below it. Switch branches (double-click) and watch the order.
  - Worktree (toolbar) → "Existing branch": paste origin/remote-only-feature (or just
    remote-only-feature) into the field, or pick from the dropdown; it becomes a local tracking
    branch in the new worktree. Open the worktree in a new tab from the sidebar.
  - The toolbar's editor button (Ctrl+Shift+E) opens the repo in VS Code, or the editor set in
    Settings → Editor and tools → Editor / IDE.
  - Commands (toolbar, or Ctrl+`): every git command Gitout ran, with output.
  - Make the window narrow: toolbar labels collapse to icons instead of overlapping the branch.
EOF2
launch app
