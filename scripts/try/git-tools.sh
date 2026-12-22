#!/usr/bin/env bash
# Gitout as git's difftool and mergetool, from a terminal.
source "$(dirname "$0")/common.sh"
scenario git-tools
new_repo app
write app/greeting.txt 'Hello' 'from the base' 'version' 'end'
commit_all app "Base"
git -C app checkout -q -b other
write app/greeting.txt 'Hello' 'from OTHER' 'version' 'end'
commit_all app "Other"
git -C app checkout -q main
write app/greeting.txt 'Hello' 'from MAIN' 'version' 'end'
commit_all app "Main"
git -C app merge -q other >/dev/null 2>&1 || true

bin=$(gitout_bin)
notes <<EOF2
\`app\` has a conflicted merge in greeting.txt. Gitout opens on it now, and this terminal becomes a
shell inside app with the scratch git config ($GIT_CONFIG_GLOBAL), so registering Gitout
there does not change your real ~/.gitconfig.

Try:
  1. In Gitout: View → Settings… → Editor and tools → "Use Gitout as git's diff and merge tool…".
     It shows the git config commands, then runs them on Register.
  2. In this shell:
       git mergetool --tool=gitout     (or plain \`git mergetool\` if you ticked "make it the default")
     The merge window opens on greeting.txt. "Save and mark resolved" exits 0 and git marks it
     resolved; closing without it leaves the file conflicted.
       git difftool --tool=gitout HEAD~1   (after resolving and committing, or on any changes)
  3. exit this shell when done.
Or skip registering and run the window directly:
       $bin --difftool <old file> <new file>
EOF2
if [ -n "${NO_LAUNCH:-}" ]; then
    echo "NO_LAUNCH set; would run $bin app and a shell in app"
    exit 0
fi
"$bin" app >/dev/null 2>&1 &
cd app
echo "(Gitout is starting; type exit to leave this shell)"
PS1='[gitout git-tools] \w $ ' bash --norc -i
