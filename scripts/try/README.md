# Try-out scripts

Each script builds a fresh scratch repository set up for one scenario, prints what to try, and opens
Gitout on it. Rerun a script to start that scenario over.

| Script | Scenario |
|---|---|
| `merge-tool.sh` | A merge in progress with conflicts: the built-in three-way merge tool |
| `diff.sh` | Staged and unstaged changes with long lines: diff panes, wrap / sideways scrolling, the diff tool |
| `submodules.sh` | Submodules not cloned, modified, and at another commit: update, open, add, remove |
| `push.sh` | Pushes git rejects (rewritten history, unseen remote commits): the force push options |
| `git-tools.sh` | Registering Gitout as git's difftool / mergetool and running `git mergetool` from a shell |
| `branches.sh` | Branches, favorites, a remote-only branch for Add worktree, editor button, commands panel |
| `groups.sh` | Front-end, back-end and database changes with a `.gitout-groups` file: change groups |
| `clean.sh` | Deletes everything the scripts made |

```sh
scripts/try/merge-tool.sh
```

- Everything is created under `/tmp/gitout-try` (set `TRY_DIR` to change it).
- Your own setup is never touched: git uses a scratch global config there (`GIT_CONFIG_GLOBAL`), and
  Gitout keeps its settings and recent repositories per scenario (`XDG_DATA_HOME`).
- The release build of this checkout is built and used. Set `GITOUT=/path/to/gitout` to try another
  build, such as one unpacked from `dist/`.
- `NO_LAUNCH=1` only builds the repositories.
- Linux. On macOS the scripts need GNU sed, and Gitout's settings are not isolated.
