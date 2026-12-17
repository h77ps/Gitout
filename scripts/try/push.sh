#!/usr/bin/env bash
# Pushes that git rejects, for the force push options.
source "$(dirname "$0")/common.sh"
scenario push
git init -q --bare -b main remote.git
git clone -q remote.git app 2>/dev/null
write app/README.md '# Push playground'
commit_all app "Initial version"
git -C app push -q -u origin main
write app/feature.txt 'first draft'
commit_all app "Add feature"
git -C app push -q

# a teammate's clone pushes a branch `shared`
git clone -q remote.git teammate
git -C teammate checkout -q -b shared
write teammate/shared.txt 'shared work'
commit_all teammate "Start shared branch"
git -C teammate push -q -u origin shared
git -C app fetch -q
git -C app checkout -q -b shared --track origin/shared
git -C app checkout -q main

# main: amend the pushed commit, so main and origin/main have diverged
write app/feature.txt 'first draft, reworded'
git -C app add -A
git -C app commit -q --amend -m "Add feature (amended)"
# shared: the teammate pushes again; you have a local commit and have not fetched
write teammate/shared.txt 'shared work' 'teammate addition'
commit_all teammate "Teammate: more shared work"
git -C teammate push -q
write app/mine.txt 'my work on shared'
git -C app checkout -q shared
commit_all app "My work on shared"
git -C app checkout -q main

notes <<'EOF2'
`app` pushes to the local bare repository remote.git. Two branches, two kinds of rejection:
  main    you amended a commit that was already pushed (↑1 ↓1)
  shared  a teammate pushed commits you have not fetched; you have one of your own

Try:
  - On main: Push. Git rejects it as non-fast-forward → "Push rejected" offers Force push (with lease).
  - Check out shared (double-click it in the sidebar), Push: rejected as "fetch first" → the dialog
    recommends pulling and offers Force push (overwrite). Cancel and Pull instead to compare.
  - Or on shared: Push dialog → Force "With lease": refused as stale info → offers plain force.
  - The Push dialog's Force choice: No / With lease / Force (the Push button turns red).
  - Commands panel (toolbar) shows each git push that ran.
To start over, rerun the script.
EOF2
launch app
