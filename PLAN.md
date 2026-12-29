# Gitout: a cross-platform native Git client in Rust

> **Progress tracking:** this file is the source of truth. Read it at the start of every session, and update the
> checklists and "Next up" in every commit that changes what is done.
>
> Last verified against the code: 2026-12-17 (commit after `de4900f`). Items are checked only where the code
> implements them. `~` marks something partly done, with a note saying what is missing.

## Next up / in progress

The repository is on GitHub (`origin`); `.github/workflows/ci.yml` runs fmt, clippy and tests on Ubuntu,
Windows and macOS for every push. Code behind `cfg(windows)`/`cfg(unix)` is only checked there, so also run
clippy for Windows locally (`cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D
warnings`). CI failed on every push from 2026-12-18 to 12-21: on Windows, ops in tests read the runner's
system git config (`core.autocrlf=true`), so submodules were checked out with CRLF (fixed: `TestRepo` sets
`GIT_CONFIG_NOSYSTEM` for ops too; reproduce with `GIT_CONFIG_SYSTEM=<file with autocrlf = true> cargo test`);
on macOS, `view_shortcuts` pressed Ctrl instead of Cmd for Ctrl/Cmd+1..3 (a test bug: the app was right; the
test now checks both keyboards on every OS). macOS jobs are also sometimes never given a runner by GitHub. `gh`
is installed and logged in, for reading CI runs (`gh run list`, `gh run view <id> --log-failed`). Before every
commit, run the local gates:
`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

1. **Finish the manual end-to-end pass** (see Verification). Done on 2026-12-17: the app launches, opens a
   repo from argv and renders correctly. Live refresh picked up terminal `git add`, `commit`, a conflicting
   `merge` (banner and conflict controls appeared) and `worktree add` within about 1.5s. **Not yet done:** anything that
   needs clicking (dialogs, staging hunks, the rebase editor, push), because this machine has no input
   automation (xdotool/Xvfb). This needs either a person clicking through or xdotool installed. (Automated
   runs: unset `WAYLAND_DISPLAY` so the app runs on XWayland, and set `XDG_DATA_HOME`/`XDG_CONFIG_HOME` to a
   scratch dir so your real settings and recent repos stay untouched.)
2. **Click through the features added since the last pass** (`scripts/try/*.sh` set up a scratch repository
   per scenario and open the app on it; see `scripts/try/README.md`), all unit-tested but never used in the
   running app: Compare view, history multi-select + cherry-pick, drag to reorder in the rebase editor,
   error details window, diff/merge tool settings and "Open in diff tool" menus, Changes List/Tree toggle and folder menus, branch favorites, branch order by recent use, sidebar Collapse all / Expand all, branch multi-select (Ctrl/Shift+click) and Delete N branches, Add worktree from a remote branch (and the remembered mode, the new worktree opening in a tab, the remove question on closing its tab: Remove, Keep, Cancel, Remember, a dirty worktree, Close other tabs, the Settings row), the Settings pages, Open in editor, the built-in diff and merge tools (typing in the result especially), Save and mark resolved from `git mergetool`, the Settings register dialog, the submodule menu, Add submodule and Remove submodule, the force push buttons, sideways scrolling and the wrap toggle in diffs, tab pinning and dragging, submodule update to latest, the double-click setting, the UI scale slider, resizing the commit details panel, the merge tool file menu and Next button, squashing commits (the disabled reasons, the dialog, squashing in the middle of a branch), uncommit (the Changes button, the history menu, the pushed warning, the message coming back), undo and redo (toolbar, Ctrl+Z / Ctrl+Shift+Z, the toast's Undo button, the confirmation, View → Undo history; try discard, stash, merge, squash, branch delete), HEAD history (View menu, its right-click menu, live update after terminal commands), change groups (`scripts/try/groups.sh`: turn them on in Settings, the group tabs, pick files with Ctrl/Shift+click, drag them onto a tab, + with picked files, By rules, commit one group, undo it, edit the rules), text selection in the diff panes (drag in unified and side by side, Shift+click to extend, dragging past the top or bottom scrolls, Ctrl+C and the right-click Copy / Copy line, a click still picks lines for staging), Open in editor on a file or folder (Changes, conflicts, history and compare file lists), Terminal mode (Ctrl+` there and back, scrolling in Claude Code, `less` and a plain shell, Shift+wheel, Ctrl+H and Ctrl+Shift+G, typing, Ctrl+C, copy/paste with Ctrl+Shift+C/V, `less`/`vim`, resizing the window, new/close/rename/restart tabs, the Shell dropdown and Custom…, leaving and coming back to a running command, Windows shells).
3. **Undo (Phase 8):** all six steps done in code and tests; not yet clicked through (item 2).
4. **Rename to Gitout (Phase 9):** 9.1 to 9.5 done. Left:
   9.6 (release), 9.7 (check an upgrade on each OS). The local folder is still `oxigit`.
5. **macOS release:** run `scripts/release-macos.sh` on a Mac. The script is written but has never been run.
6. **Release process** (v0.1.0 to v0.18.1 done on 2026-12-28): `scripts/make-release.sh [minor|patch|major|X.Y.Z]`
   (`--dry-run` to preview) bumps the version (workspace, core, the app's dependency on core, `Cargo.lock`, this
   line), runs fmt/clippy/tests, builds Linux + Windows into `dist/` with `scripts/release.sh`, checks the
   archives and checksums, then commits "Release X.Y.Z" and tags `vX.Y.Z`. It refuses a dirty tree, an existing
   tag, or no commits since the last tag. **Publishing:** `git push origin HEAD vX.Y.Z` runs
   `.github/workflows/release.yml`: Linux (Ubuntu 22.04, so glibc 2.35+) and Windows (MinGW cross-build, DLL
   check) via `scripts/release.sh`, macOS universal via `scripts/release-macos.sh` on a GitHub Mac, then a
   GitHub release with all archives and `SHA256SUMS.txt`. **Releasing from GitHub:** Actions > Release > Run
   workflow, pick minor/patch/major or type a version: a `prepare` job runs `make-release.sh --no-archives` on
   master, pushes the commit and tag, and the same run builds and publishes (a tag pushed by a workflow starts
   no other run). "build only" makes the archives as run artifacts and publishes nothing. v0.10.0 was the first
   tag pushed with the workflow; the Run workflow release is not yet tried on GitHub (branch protection on
   master would block its push).
   **Speed (2026-12-21):** a release took ~25 min: ~10 for "Version and tag" (clippy + tests from scratch),
   no build cache in any job, the macOS universal build (two targets) and waiting for a Mac runner. Now
   "Version and tag" asks `gh run list` for CI's result on the commit and passes `make-release.sh
   --skip-checks` when it passed (otherwise the checks run as before), and the build jobs use
   `Swatinem/rust-cache` (caches are per branch: Run workflow runs on master reuse them, a pushed tag only
   gets master's). Not yet tried on GitHub.
   **Mac runners (2026-12-23):** the 0.15.0 and 0.16.0 runs failed because GitHub had no free macOS arm64
   runner: the job was cancelled with no steps run ("not acquired by Runner of type hosted"), and publishing
   waited for it. Now `publish` needs only Linux and Windows, and a `macos-upload` job adds the macOS zip and
   its line in `SHA256SUMS.txt` to the published release (`--clobber`, so a re-run is safe).
   `.github/workflows/release-retry.yml` re-runs a failed Release run's failed jobs once when none of them
   started (0 steps). The 0.16.0 re-run got no arm64 Mac either, and CI's macOS test job had the same problem,
   so CI and the release's macOS job now run on `macos-15-intel` (the app is still universal). Not yet tried on GitHub.

## Context
The goal is a native desktop Git client for Windows, Linux and macOS. It should cover a developer's everyday
workflow: branches, commits, working changes and worktrees, plus merge, rebase, reset, stash, cherry-pick,
revert, tags and remotes.

Decisions made:
- **UI: egui/eframe.** It is the easiest to work with, mature, and builds one native binary per OS without a webview.
- **Git backend: hybrid.** `git2` (libgit2, vendored) handles fast reads. The system `git` CLI handles every write,
  so hooks, config, credential helpers and GPG signing behave exactly as they do in the terminal. Git must be
  installed. The app checks for it at startup and shows a clear error if it is missing.

Toolchain: Rust 1.99, git 2.56. egui/eframe 0.38.

## Architecture
A Cargo workspace with a strict split between UI and git logic:

```
gitout/
  crates/
    gitout-core/       # no UI deps; unit + integration tested (tests/ builds throwaway repos)
      src/repo.rs      # Repo handle: open/discover, git2::Repository + workdir, CLI env
      src/cli.rs       # GitCli: runs `git`, captures output, streams progress, command log
      src/model.rs     # plain data: CommitInfo, BranchInfo, FileStatus, diffs, RepoState, TodoItem…
      src/read/        # git2 queries: log, status, diff, refs, worktree
      src/ops/         # Op enum, all CLI mutations; rebase.rs builds todo files
      src/graph.rs     # commit-graph lane assignment
      src/patch.rs     # hunk/line patch generation for partial staging
      src/undo.rs      # undo journal: before/after ref states, undo_check, Op::Undo
      src/helper.rs    # --sequence-editor helper mode
    gitout-app/        # eframe binary (package name `gitout`)
      src/main.rs      # dispatches helper modes (--sequence-editor, --askpass), then the window
      src/app.rs       # top-level app, tabs, global dialogs (open/clone/init), settings window, toasts
      src/tab.rs       # per-repo tab state; Action enum handled once per frame
      src/worker.rs    # background thread per repo: Request in, Response out
      src/watcher.rs   # notify-debouncer-mini watcher, sends a refresh when relevant files change
      src/views/       # sidebar, history, changes, diff, rebase editor, repo (toolbar, banner, command log)
      src/dialogs.rs, askpass.rs, settings.rs, theme.rs, highlight.rs, util.rs
```

How it differs from the original plan: reword and custom squash messages are applied by `exec` lines in the todo
list (`ops/rebase.rs`) instead of a separate `--message-editor` helper mode. Views were combined into fewer files.

### Design points
- **Threading:** each repo tab owns a worker thread. The UI sends requests and drains responses every frame,
  calling `request_repaint` when results arrive. Long operations stream progress lines into the command log.
- **One executable, several modes:** git gets `GIT_SEQUENCE_EDITOR="<gitout-exe> --sequence-editor"`, and
  `--askpass` opens a small password prompt for credentials.
- **Repo state awareness:** while a merge, rebase, cherry-pick or revert is in progress, a banner shows
  Continue / Skip / Abort and the conflicted files.
- **Refreshing:** the watcher ignores `.git/objects` noise and gitignored paths, so external `git` commands show up live.

## Implementation phases

### Phase 1: Skeleton
- [x] Workspace, `.gitignore`, `rustfmt.toml`
- [x] `GitCli` with env control and typed errors
- [x] `Repo::open` / discover
- [x] Worker thread and request/response loop
- [x] eframe window, open-repo dialog, tabs
- [x] Settings persistence (open tabs, recent repos, theme, zoom, diff context…)
- [x] Git presence/version check at startup
- [x] Local quality gates: fmt, clippy `-D warnings`, tests. (`.github/workflows/ci.yml` exists but is unused; development is local only.)

### Phase 2: Read views
- [x] Status (staged/unstaged/untracked/conflicted)
- [x] Changes list: List/Tree toggle (saved in settings). Tree mode groups files by folder, folders first, single-child folder chains compacted (`crates/core/src/`); right-click a folder to stage, unstage or discard everything in it, or copy its path. Conflicts stay a flat list. Seen rendering in the running app; folder menus not yet clicked.
- [x] Diff model and diff viewer
- [x] Log with graph lanes (unit tests: linear, branch/merge, octopus)
- [x] Refs: local branches with ahead/behind, remotes, remote branches, tags
- [x] Stashes and worktrees listed in the sidebar
- [x] Sidebar with filter box
- [x] History view: graph, ref badges, search (message/author/SHA), commit detail with per-file diff, copy SHA
- [x] Paged log loading ("Load more")

### Phase 3: Core writes
- [x] Stage/unstage/discard per file
- [x] Stage/unstage per hunk and per line (generated patches through `git apply --cached`)
- [x] Commit, amend, sign-off (signing follows git config)
- [x] Branches: create from any commit, checkout, rename, delete (force with confirm), set upstream
- [x] Checkout with a dirty tree: prompts to stash or carry changes, or cancel
- [x] Checkout remote branch as a tracking branch
- [x] Compare with HEAD: from the context menu on branches, remote branches, tags and commits. Shows commits ahead/behind and a three-dot diff (`Repo::compare`, Compare view). Not yet clicked through in the running app.
- [x] Fetch (all/prune), pull (merge or rebase), push (set upstream, `--force-with-lease`), delete remote branch
- [x] Askpass helper for HTTPS/SSH credentials
- [x] Remotes: add/remove/rename
- [x] Stash: push (message, untracked, keep index), apply, pop, drop, show diff (selecting a stash opens it in history)
- [x] Tags: lightweight/annotated create, delete, push
- [x] Reset soft/mixed/hard (hard needs confirmation)
- [x] Revert (including merge commits)
- [x] Cherry-pick single commits, or several at once: Ctrl/Cmd+click and Shift+click select commits in history, which are applied oldest first. Not yet clicked through in the running app.
- [x] Checkout a file at a revision

### Phase 4: Advanced workflows
- [x] Merge: ff / no-ff / ff-only / squash
- [x] Conflict UI: ours / theirs / external mergetool / mark resolved; continue / abort
- [x] Rebase onto a branch or commit, with autostash
- [x] Interactive rebase editor: actions per line, reword/squash messages, validation, reordering by drag handle (with a drop indicator) or up/down buttons. Drag not yet tried in the running app.
- [x] Edit stops, continue / skip / abort
- [x] In-progress banner (merge/rebase/cherry-pick/revert)
- [x] Worktrees: list (branch/lock/prunable), add (new branch, existing, detached), remove (force), lock/unlock, prune, open in a new tab
- [x] File watcher with live refresh
- [x] Syntax highlighting in diffs (syntect, can be turned off)
- [x] Git commands panel (toolbar "Commands" toggle, Ctrl+L, or View menu; saved in settings): every git CLI call with status, duration, time and expandable output. Command lines are shell-quoted so they paste into a terminal; right-click to copy a command or its output, plus Copy all and Clear. Notes that most reads use libgit2 and are not listed.
- [x] Sidebar branches: current branch on top, then favorites (star via right-click; saved in settings per repository, keyed by the main worktree so all worktrees share them), then the rest, most recently used first. `BranchInfo::last_used` = the latest of: switching to or
  away from it ("checkout: moving from A to B" in HEAD's reflog, newest 2000 entries) and the branch's own
  reflog (commits, creation, resets); with neither, its newest commit's date. Favorites stay in name order.
  Seen rendering; the favorite menu not yet clicked. Core test with fixed reflog times.
- [x] Sidebar Collapse all / Expand all button beside the filter: closes every section and the remotes inside
  Remotes (those once Remotes is next drawn); when all are closed it offers Expand all (top-level sections
  only). `Fold` is passed through the sections, which report whether any is open. Test over real frames.
- [x] Sidebar branch multi-select: Ctrl+click (Cmd on macOS) picks or unpicks, Shift+click picks the range from
  the last click (in the order shown), a plain click clears the picks and acts as before, Escape clears them;
  the current branch is never picked. Right-click a picked branch: "Delete N branches…" (`Dialog::DeleteBranches`,
  force checkbox) runs one `Op::DeleteBranches` (`git branch -d|-D -- a b c`). Without force git deletes the
  merged ones and refuses the rest; that partial result is still recorded for undo (the journal now records a
  failed op that changed something), and its error toast carries the Undo button. Tests: `pick_click`, the
  dialog, and core (partial delete undone, forced delete round trip).
- [x] Add worktree, existing branch: an editable field with a local/remote dropdown. A pasted `remote/branch`, or a name that exists only on a remote, is fetched if needed and checked out as a local tracking branch (core integration test).
- [x] Repository tabs show only the repo name; the branch is in the toolbar and the tab tooltip.
- [x] Open in editor: toolbar button next to Commands, Repository menu item and Ctrl+Shift+E open the tab's folder with the command from Settings → Editor / IDE (default `code`; on macOS `open -a "Visual Studio Code"`). `{path}` places the folder, otherwise it is appended; Windows runs it through `cmd /C` so `code.cmd` works. The button is named after the editor (VS Code, Zed, IntelliJ IDEA…). Launch unit-tested with a stand-in command, and seen opening VS Code on Linux from the running app (2026-12-17); the button itself not yet clicked.
- [x] Toolbar fits narrow windows: the branch is laid out first on the right (truncated when long), buttons drop their labels when they would not fit, and anything left over is clipped instead of overlapping. Checked in screenshots at 1280, 1000 and 800 px.
- [x] Tabs: pin from the tab's right-click menu (pin icon, no close button; Ctrl+W, middle-click and Close
  refuse until unpinned; pinned tabs reopen at startup). Pinned tabs are always grouped on the left. Drag a tab
  to move it (a marker shows where it lands; it stays inside its group), or Move left/right in the menu; Close
  other tabs keeps pinned ones. Ordering rules unit-tested; pinned tab seen in screenshots; dragging not yet
  tried by hand.
- [x] Submodules: update to the latest remote commits (`--remote`) from the toolbar button's right-click menu,
  the sidebar menu (one or all) and the Repository menu. The toolbar button is now "Update submodules".
  Its warning outline (submodules needing an update) is painted inside the button (`theme::add_outlined`)
  instead of set as its stroke, which made it 1 px taller and clipped at the bottom of the toolbar (2026-12-21,
  1 test). That was not enough: on Windows at 115% it was still cut off. The button row clipped to its
  `max_rect`, one control tall, which ended exactly at the buttons' bottom edge (0 px to spare), so pixel
  rounding at fractional scales cut the outline. The row now clips sideways only (1 test renders the toolbar
  at 1.0 to 1.75 and wants a screen pixel to spare; it fails with the old clip).
- [x] On/off buttons (History's "HEAD only" and "Remote branches", the toolbar's "Commands") use
  `theme::toggle_button`: a highlighted frame while on, flat while off. The history ones looked the same
  either way (2026-12-21, 1 test).
- [x] Toolbar: the current branch (with ahead ↑ / behind ↓) is at the far left, before the buttons, instead
  of the far right (2026-12-21; 1 test drawing the toolbar of a real tab).
- [x] Settings: "Pull" is Rebase (default) or Merge (`Settings::pull_mode`, replacing the "Pull uses rebase"
  checkbox, whose saved value is dropped, so everyone starts on Rebase). The Pull button's tooltip names the
  mode; its right-click menu still offers both. A merge pull is labelled "Pull (merge)" (2026-12-21, 1 test).
- [x] Settings: what double-clicking a file in Changes does (stage/unstage, open in the diff tool, nothing);
  UI scale is applied when the slider drag ends.
- [x] History: the table fills the window and shrinks with it (description takes what is left, author/date
  scale within limits, a wide graph is capped), scrolling sideways below its minimum width. The commit details
  panel keeps the height the user dragged it to. Ref labels have darker fills (white text at least 5.5:1) and
  an outline.
- [x] History: "Remote branches" toggle above the table hides remote branches, their labels and the commits
  only they reach (saved setting, applies to all tabs). Core `Repo::log_with(limit, remotes)` tested.
- [x] Contrast: buttons, checkboxes, dropdowns and text fields have their own fill and a border, so they stand
  apart from dialog and panel backgrounds in both themes (contrast ratios held by a unit test).
- [x] Long lines in diffs: unified diff rows are as wide as the longest line, so the pane scrolls sideways;
  side by side (panes and diff tool) gets a horizontal scrollbar besides Shift+wheel. A wrap toggle (pane header
  icon, saved in settings; "Wrap lines" in the diff tool) wraps long lines instead; rows of differing heights
  are virtualised (`sxs::variable_rows`), and wrapping is exact for the monospace font (unit test against egui's
  layout). Seen in screenshots, all four combinations; scrolling and the toggle not yet used by hand.
- [x] Force push: the Push dialog chooses No / With lease (`--force-with-lease`) / Force (`--force`). When git
  rejects a push, a "Push rejected" dialog offers the force that would get through: with lease for
  "non-fast-forward" (branch rewritten by a rebase or amend), plain force for "fetch first" (unseen commits on
  the remote; the dialog recommends pulling) and when the lease is refused ("stale info"). Core integration test
  (lease refused, plain force overwrites); unit tests on git's messages; both dialogs seen in the running app
  after real rejected pushes. The force buttons not yet clicked.
- [x] Submodules: sidebar section listing each submodule with its state (not cloned, at another commit than
  recorded, modified inside); toolbar "Submodules" button (only when there are any; outlined amber when one
  needs attention) and Repository menu run `git submodule update --init --recursive`. Per submodule: Update,
  open in a new tab (or double-click), copy URL/path, Remove… (deinit + `git rm`, staged). Add submodule dialog
  (path defaults to the repository name; nested submodules are fetched too). Core integration tests with nested
  submodules; the update was run from the running app on a scratch clone and checked out both levels. Note: git
  refuses submodules with local-folder URLs unless `protocol.file.allow=always` (git's own rule, shown as the
  error toast).

### Phase 5: Polish and packaging
- [x] Keyboard shortcuts: open (Cmd/Ctrl+O), close tab (W), refresh (F5, R), Changes/History views (1/2), next tab (Ctrl+Tab), commit (Cmd/Ctrl+Enter)
- [x] Dark/light theme, zoom
- [x] About window: author (Alexander Tsanoff), license, "Built with" credits, and an expandable list of all bundled open-source components (from `assets/third_party.txt`). `scripts/third_party_notices.py` generates that list and `THIRD_PARTY_NOTICES.md` (license texts for every crate in the Linux/Windows/macOS builds, libgit2's bundled C code, fonts, icons). Release scripts ship the notices and refuse to run if they are stale.
- [x] Modern look (`theme.rs`): bundled Inter, Inter SemiBold and JetBrains Mono, all subset to drop private-use glyphs that would hide the icons (a test guards this); Phosphor icons (`egui-phosphor`) instead of emoji; custom dark and light palettes with a darker sidebar and tab strip, flat toolbar buttons, accent primary buttons (Commit, Continue, Open), small-caps section titles, M/A/D badges, rounded ref labels in history, softer shadows, and a window clear colour that matches the theme. Checked from screenshots in both themes.
- [x] Settings: theme, zoom, diff context, log page size, highlighting, pull mode, fetch prune, external diff/merge tool (empty = git's `diff.tool`/`merge.tool`; with none configured you get a clear error instead of git falling back to a terminal tool). "Open in diff tool" is in the context menus for unstaged and staged files, commit files and compare files. The diff tool runs detached and failures are reported.
- [x] Error reporting: toasts with a cleaned-up summary. Failed ops and clone also have a "Details…" button that opens a window with git's full output, selectable and copyable. View → "Last error details…" reopens it after the toast is gone. Not yet clicked through in the running app.
- [x] Large-repo safeguards: paged log, diffs capped at 50,000 lines with a warning
- [~] Release builds per OS, built locally with no CI (`scripts/`, `packaging/`):
  - [x] Linux x86_64 tar.gz: binary, `.desktop`, icon, `install.sh` into `~/.local`. Built on Fedora 45, so it **needs
    glibc 2.44+** (chosen deliberately; for wider reach, build in an older container). Tested: unpack, install,
    launch.
  - [x] Windows x86_64 zip, cross-built with MinGW (`.cargo/config.toml`, crt-static): GUI subsystem, icon and
    version info embedded, no non-system DLLs. **Never run on Windows** (no Wine here).
  - [ ] macOS universal `.app` zip through `scripts/release-macos.sh` (lipo, icns, ad-hoc signed, not notarized). Must be
    built on a Mac; not yet run.
  - Window icon: set through eframe, and on Wayland through the `.desktop` app ID. It shows no icon under X11/XWayland
    (`_NET_WM_ICON` is empty); low priority.

### Phase 6: Built-in diff and merge tools
Merge tool modelled on Rider's: left (ours) | editable result | right (theirs). Both tools open inside the repo
tab. External tools stay available from context menus.
- [x] Core engine: `similar` (Histogram) line diffs. `textdiff.rs`: lines that keep their terminators,
  side-by-side rows with fillers, numbered changes, and word-level ranges. `merge.rs`: `Merge3` chunks
  (unchanged / ours / theirs / both / conflict) and `auto_merge`. Clean merges match `git merge-file` on 194
  generated cases.
- [x] Readers: `conflict_versions` (index stages, with side labels per merge/rebase/cherry-pick/revert) and
  `file_versions` for every `DiffTarget`. Binary, non-UTF-8 and files over 8 MB are refused.
  `Op::SaveMergeResult` writes the file and optionally `git add`s it.
- [x] Side-by-side diff tool (`View::DiffTool`, `views/difftool.rs`): whole files aligned with fillers, syntax
  and word highlights, similar lines paired within replaced blocks, change counter, previous/next change
  (F7 / Shift+F7), ignore whitespace, shift+wheel horizontal scroll, reloads when the working tree changes.
  Opened by "Open in diff tool" in Changes, History and Compare (now also for untracked files); "Open in
  external diff tool" sits next to it. Shared renderer `views/sxs.rs`.
- [x] Unified / Side-by-side toggle in the diff panes (saved in settings). Hunk stage/unstage/discard buttons work
  in both; single-line staging is unified only. Seen in screenshots; not yet clicked.
- [x] Merge tool state (`merge_state.rs`): result starts as the base; apply / ignore per side, both sides of a
  conflict in the order applied, identical changes decided once, apply non-conflicting (one undo step), take
  all from one side, reset, own undo/redo (typing grouped), free editing that remaps chunk ranges and marks
  edited chunks, navigation. Unit tests include a 2,000-step randomised check that chunks always cover the result.
- [x] Merge tool view (`views/merge.rs`, `View::Merge`): ours | editable result (syntax colours, line numbers) |
  theirs, side columns scrolled to match the result, curved connectors and » / ✕ buttons in the gutters,
  current change outlined. Toolbar: change/conflict counts, previous/next change and conflict (F7, Shift+F7,
  Alt+F7, Alt+Shift+F7), apply non-conflicting, take all (ours / theirs / reset), undo/redo (Ctrl+Z, Ctrl+Shift+Z),
  Save (Ctrl+S), Save and mark resolved (asks when anything is undecided; closes on success), external tool.
  Asks before closing with unsaved changes. Opened by double-click or "Resolve…" in the Conflicts list, and from
  the conflict banner; "Open in external merge tool" stays in the menu. Seen in screenshots (dark and light,
  before and after applying); render and keyboard tests; not yet clicked or typed into by hand.
- [x] Git's own tools (`standalone.rs`, `gitout_core::gittools`): `gitout --difftool LOCAL REMOTE [PATH]` and
  `gitout --mergetool BASE LOCAL REMOTE MERGED` open a window with just that tool (theme and zoom from
  Settings; no external-tool buttons). The merge tool writes MERGED and exits 0 only after "Save and mark
  resolved", otherwise 1 (`trustExitCode`). Inside a repo the columns get branch names. Settings → "Use Gitout
  as git's diff and merge tool…" shows the `git config --global` commands, then runs them (optionally also
  setting `diff.tool` / `merge.tool`). Integration tests run real `git difftool` / `git mergetool` through the
  registered command. Checked in the running app with a scratch global config: `git mergetool --tool=gitout`
  opened the merge window on the conflicted file, and closing it without resolving left the file conflicted;
  `git difftool --tool=gitout` opened the diff window.
- [x] Choosing which conflict to resolve: the merge tool's file name is a menu of every conflicted file both
  sides changed (switching with unsaved edits asks "Discard and open …"), and once the open file is resolved a
  "Next: …" button opens the next one. The merge banner's button becomes a "Resolve in merge tool" menu when
  several files can be merged. (Each file in Changes → Conflicts already had Resolve…, double-click and a menu.)
- [x] Squash: with 2+ commits selected in history, "Squash N commits…" (right-click menu and the selection
  bar) opens a dialog whose message starts as the commits' messages, oldest first, a blank line apart. Allowed
  only for an unbroken run on the checked-out branch, no merge in or after it, nothing on another local branch,
  all authored by you (`user.email`), no merge/rebase in progress; otherwise the item is disabled with the
  reason. Pushed commits can be squashed: the dialog warns which remote branches have them and that the next
  push needs force (offered when the push is refused). Core `Repo::squash_check` + `Op::Squash`: one `commit-tree` with the newest commit's
  tree and the oldest's author, then `reset --soft` (run ends at the tip) or `rebase --autostash --onto` (later
  commits replayed; cannot conflict). 8 core tests (tip, middle with uncommitted work, author, staged changes,
  pushed commits then a force push, every refusal).
- [x] Uncommit: "Uncommit last commit" under the Commit button in Changes, and "Uncommit (keep changes
  staged)…" in the history menu of the HEAD commit. Core `Repo::uncommit_check` (HEAD is still that commit, no
  merge/rebase in progress, exactly one parent: not the first commit, not a merge) + `Op::Uncommit` (`reset
  --soft` to the parent). The app checks, then a dialog asks, warning which remote branches already have it;
  afterwards its changes are staged (what was staged/unstaged before stays) and its message goes back in an
  empty commit box. 4 core tests, 2 app tests.

### Phase 7: Terminal mode
- [x] Third sidebar mode **Terminal** (Ctrl+` or Ctrl+3, View menu): a real terminal (`alacritty_terminal` 0.26 engine,
  our own egui widget in `terminal/view.rs`) running a shell in the root of the repository, submodule or
  worktree the tab shows. Several terminal tabs per repository (+, X, middle-click, right-click Rename /
  Restart / Close / Close others); they live on the repository tab, so other modes and coming back leave them
  running, and closing the repository tab ends them. "The shell exited" bar with Restart / Close.
- [x] Terminal mouse wheel like other terminals (2026-12-18): a program that asks for mouse reports
  (Claude Code, vim with the mouse on, htop) gets wheel reports (SGR, UTF-8 or the old encoding, Ctrl/Alt
  added) at the cell under the pointer; a full-screen program without them gets arrow keys (only while it
  allows alternate scroll); otherwise, or with Shift, the terminal's own history scrolls. Before, Claude Code
  got arrow keys and moved through its prompt history. `wheel_action` unit test, plus real-shell tests: plain
  output scrolls back for a wheel, a Wayland wheel and a trackpad, in the bare view and in Terminal mode, and a
  program with SGR mouse on receives `ESC[<64;…M` (both fail without the change).
- [x] Shell dropdown: installed shells (`$SHELL` and `/etc/shells` on Unix; PowerShell 7, Windows PowerShell,
  Command Prompt, Git Bash, WSL on Windows) plus Custom…; saved as `terminal_shell`.
- [x] Input: text, keys with xterm sequences (application cursor mode, modifiers), Ctrl+letters (Ctrl+C/X/V
  go to the shell; Ctrl+Shift+C/V copy and paste, ⌘C/⌘V on macOS), bracketed paste, Shift+PageUp/Down and the
  wheel through 10 000 lines of history (arrow keys in full-screen programs), drag/double/triple-click
  selection, menu with Copy / Paste / Select all / Clear scrollback. App shortcuts shells need (Ctrl+W,
  Ctrl+R, Ctrl+O, Ctrl+H, F5…) go to the terminal while it has the keyboard; Ctrl+`, Ctrl+Shift+G, Ctrl+1/2/3
  and Ctrl+Tab still switch.
- [x] View shortcuts (`view_shortcut`/`next_view` in `app.rs`): Ctrl+Shift+G Changes, Ctrl+H History, Ctrl+`
  Terminal and back to the view it was opened from; Ctrl/Cmd+1/2/3 as before. They use the Control key on
  macOS too (Cmd+H hides the app, Cmd+` cycles windows). The Git commands panel moved from Ctrl+` to Ctrl+L.
- [x] Drawing: 16/256/24-bit colours with dark and light palettes, bold, italic, underline, strikethrough,
  inverse, dim, wide characters, block/beam/underline cursor (hollow when unfocused), "lines back" badge.
- [x] Tests: shell list parsing and choice, key bytes, colours, runs, paste; real shells started headless
  (output + exit code, start folder + typed input, resize); the view keeps sessions across hidden frames;
  core test that a subfolder, a submodule, a nested submodule and a linked worktree open at their own root.
  Seen running (screenshots, dark and light): bash in the repository root, `git log --graph --color`,
  `ls --color` and every text attribute. Windows build compiles and imports only system DLLs; not run on
  Windows.
- [ ] Mouse reporting to programs that ask for it (htop, vim with `mouse=a`), and the terminal's own
  hyperlinks; not done.

### Phase 8: Undo

Goal: Ctrl+Z, or the toolbar's Undo button, reverses the last thing done in Gitout (commit, amend, merge,
rebase, squash, cherry-pick, revert, pull, reset, checkout, discard, branch/tag/stash changes). Before it does
anything, it says what it will do ("Undo: Merge feature into main").

**Approach: our own undo journal, not per-operation inverses.** Before each `Op` the worker records a
*before* state, and after it succeeds, an *after* state:
- HEAD (branch name, or the commit when detached) and the tip of every local branch and tag, plus `refs/stash`
  with its entries.
- The upstream config of branches the op touches (so a deleted or renamed branch comes back tracking the same
  remote branch).
- For ops that destroy work (Discard, reset --hard, StashDrop, CheckoutFileAt). Not before ordinary
  checkouts (decided 2026-12-18: git already refuses a checkout that would overwrite changes): a **snapshot commit** of the index and working tree, untracked files included. It is
  built with a temporary `GIT_INDEX_FILE`, `add -A`, `write-tree` and `commit-tree`, so the real index and
  files stay untouched. Ignored files are not saved.

Undo then works the same way for every op, using the difference between *before* and *after*:
1. **Check** (`Repo::undo_check`, same idea as `squash_check`): every ref the op moved must still be where
   the op left it. No merge or rebase may be in progress. Uncommitted changes must not be in the way.
   Otherwise refuse with the reason ("main has moved since: 2 new commits"). This is what stops an undo
   from throwing away later work, including work done in the terminal.
2. **Restore refs:** branches and tags go back to their before tips. Created ones are deleted and deleted ones
   recreated, with their upstream. HEAD goes back to its branch: `checkout` when it changed, `reset --keep`
   when only the tip moved (it refuses rather than overwrite local changes).
3. **Restore files** when there is a snapshot: the index and working tree go back to it.
4. Stash: a dropped entry comes back with `git stash store <sha>`, and a pushed one is popped again.

Each undo is itself recorded, so **redo** (Ctrl+Shift+Z) is the undo of an undo. Doing a new op clears
the redo list.

**Storage:** in memory only, per repository tab, the last 50 entries; closing the tab or the app
clears it (decided 2026-12-18). No hidden refs are needed: snapshot commits and dropped stashes are
unreachable objects, which `git gc` keeps for two weeks (`gc.pruneExpire`), far longer than a session.

**Cannot be undone** (the button stays disabled and says why): Push, DeleteRemoteBranch, PushTag (other people
may already have them), worktree remove (files are gone), submodule add/remove/update, and remote config
changes (possible later). Undo never offers to un-push with a force push (decided 2026-12-18). Fetch changes nothing local and is skipped, not recorded. Ops run in the
terminal are not in the journal; for those, see the reflog viewer below.

**Steps** (tests first, each one a commit):
- [x] 8.1 Core `undo.rs`: `RefState` (HEAD, `refs/heads`, `refs/tags`, index tree via libgit2, so the
  command log stays quiet), `UndoJournal::run` wraps every op, `undo_mode` per op (Soft: commit, amend,
  uncommit, reset --soft; Mixed: reset --mixed, index put back with `read-tree`; Keep: merge, rebase,
  interactive rebase, cherry-pick, revert, squash, pull, via `reset --keep`), `Repo::undo_check` (refuses
  when anything is in progress, HEAD is on another branch, a changed ref moved ("main has 1 new commit
  since"), or staged changes would be lost; says what it will do and which remote branches already have the
  commits it takes off), and `Op::Undo`. An op that stops on a conflict is pending; finishing it (Continue,
  or the "Commit merge" button's `Op::Commit`) records one entry under its name, and Abort records none.
  Ops that change no refs are not recorded. The worker already runs every op through a journal; nothing
  in the UI uses it yet (8.4). 14 core tests: each op is undone back to an identical state (refs, HEAD,
  index, `status`, `diff`), plus the refusals, the pushed warning, and `reset --keep` refusing to overwrite
  a file edited after a merge. A mutation check (Keep done as Soft) fails 5 of them.
- [x] 8.2 Refs and stash (Keep mode): CreateBranch, Checkout (branch or detached), CheckoutRemote,
  RenameBranch (also of the checked-out branch), DeleteBranch, SetUpstream, CreateTag (light and annotated),
  DeleteTag, StashDrop. `RefState` also holds branch upstream config (a deleted branch comes back tracking
  the same remote branch) and the stash list with messages: undo drops entries until what is left ends the
  old list, then `stash store`s the rest, so an entry dropped from the middle returns to its place.
- [x] 8.3 Snapshots (Files mode): Discard, Discard selection (`ApplyPatch` to the working tree),
  CheckoutFileAt, reset --hard, StashPush/Apply/Pop, StashAndCheckout, merge --squash. `snapshot_files`
  copies the index to a temporary file and runs `add -A` + `write-tree` on it (fast: the stat cache comes
  along; quiet: not in the command log; ignored files are not saved, and untracked ones are). Undo moves refs
  with `update-ref`/`symbolic-ref`, then `restore_files` writes only the paths that differ (`diff-tree` of the
  two snapshots, `checkout-index` from a temporary index), removes the rest (and folders left empty), and
  puts the index back. Refused if any file or the index changed since. A Files op that changed nothing is
  not recorded.
- [x] 8.4 UI: Undo and Redo buttons in the toolbar after Refresh (hover says "Undo Merge feature"),
  Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y (Cmd on macOS; only when no text field has the keyboard, so the commit
  box keeps its own undo, and never in the terminal), View → Undo / Redo / Undo history. Every recorded op's
  toast gets an Undo button (8 s), tied to that entry: if something else was recorded since, the worker
  refuses ("That is no longer the last thing done"). The worker sends `UndoState` after each op and answers
  `CheckUndo` with the entry and its `UndoPlan`. An undo that only moves refs and takes no pushed
  commits off a branch runs at once (redo brings it back); otherwise `Dialog::Undo` lists what will change,
  with the force-push warning. Tests: worker (recorded id, state, stale Undo button refused, check, undo
  moves it to redo) and the shortcut keys. Not tried in the running app.
- [x] 8.5 Redo (core): a successful undo records its reverse on a redo list (`UndoEntry::redo`, op label "Redo
  …"), redoing records the reverse back, and a newly recorded op clears the redo list. 24 core tests in
  `tests/undo.rs`: every op above is checked by `round_trip` (undo, redo, undo again, comparing refs,
  HEAD, index, status, diff, stash list and branch config each time), plus refusals. Mutation checks:
  skipping the file restore fails 7, skipping the stash rebuild fails 2.
- [x] 8.6 HEAD history (View → "HEAD history…", `views/reflog.rs`): HEAD's reflog, newest first (500), with
  `HEAD@{n}`, short id, what moved it ("commit (amend)", "checkout"…), the rest of git's message and the time.
  Hover shows the commit summary. Right-click: Reset current branch to here…, Create branch here…, Checkout
  (detached), Show in history, Copy SHA (disabled when the commit was pruned). It reloads with every
  snapshot, so commands run in the terminal show up. Core `Repo::reflog` (1 test), `split_message`
  (1 test). The app started and ran on a scratch repository without errors; the window itself was not opened
  (no input automation).

**Decided (2026-12-18):** the journal is not kept across restarts; no un-push; no snapshots before
checkouts.

### Phase 9: Rename to Gitout

Goal: the app is called **Gitout** (binary `gitout`) everywhere, with a new icon, and people upgrading
keep their settings and their git difftool/mergetool setup. The name appears about 380 times in about 80
files; most of it is mechanical, but a few places are stored on users' machines and need migrating.

**New icon (applied in 9.3):** `packaging/icon/gitout.svg` (64 px and up: a branch leaves the bottom
commit and exits through the right edge of the tile, "git out") and `gitout-small.svg` (16 to 48 px: the same
mark inside a full tile, heavier strokes). `packaging/icon/preview.png` shows both on light and dark.
`scripts/make-icons.sh [OUT_DIR]` renders `icon.png` (512) and `icon.ico` (16-256) with ImageMagick; tried
into a scratch folder, then run over `assets/` in 9.3.

**Name check (2026-12-18):** "gitout" is already used by Jake Wharton's GitHub backup tool (the `gitout`
crate on crates.io, Docker image `jakewharton/gitout`), a NuGet .NET tool "GitOut", and an npm package.
Oxigit is not published to any of these, so nothing blocks the rename, but searches will mix them up.
Decided 2026-12-18: keep "Gitout".

Steps (each a commit; gates after each):
- [x] 9.1 Code: `git mv` the crates to `crates/gitout-core` and `crates/gitout-app`; packages `gitout-core`
  and `gitout`, library `gitout_core` (every `use oxigit_core`), binaries `gitout` and `gitout-helper`,
  `OxigitApp` → `GitoutApp`, every "Oxigit" the user sees (window title, About, dialogs, toasts, README text
  in-app), egui ids and thread names. Environment variables `OXIGIT_ASKPASS` / `OXIGIT_TODO_FILE` and the
  temporary files under `.git` (`oxigit/`, `oxigit-snapshot-index`, `oxigit-restore-index`) are only shared
  between processes of one build: rename them.
- [x] 9.2 Migration (tests first):
  - Settings: eframe stores them in a folder named after the app (`~/.local/share/oxigit/app.ron` on Linux,
    `~/Library/Application Support/Oxigit` on macOS, `%APPDATA%\Oxigit\data` on Windows). On start, if the
    Gitout folder has no settings and the Oxigit one does, copy them over (use `eframe::storage_dir`). Keep
    the `SETTINGS_KEY` value so the copied file loads.
  - Git tools: Settings → register writes `difftool.oxigit.cmd`, `mergetool.oxigit.*` and maybe
    `diff.tool`/`merge.tool = oxigit` into the global config, pointing at the old binary. When those exist,
    offer once to register Gitout instead and remove the `oxigit` entries. Also, settings that name the tool
    "oxigit" become "gitout".
- [x] 9.3 Packaging: `with_app_id("gitout")` and a matching `gitout.desktop` (Linux window grouping),
  `install.sh` installs `gitout*` and removes an old `~/.local` Oxigit install. macOS `Gitout.app`,
  bundle id `org.gitout.Gitout`, `gitout.icns`. Windows `gitout.exe`, ProductName "Gitout". Archive names in
  `release.sh`, `release-macos.sh`, `make-release.sh` and `.github/workflows/release.yml`. Regenerate
  `THIRD_PARTY_NOTICES.md` and `third_party.txt`. Run `scripts/make-icons.sh` (and point its default at the
  new assets folder).
- [x] 9.4 Docs: README (name, install paths, "Gitout, formerly Oxigit" note), this file, the try scripts,
  and the copyright line in `LICENSE-MIT` ("The Oxigit authors").
- Done (2026-12-18): one mechanical commit (`git mv` of the crates, the helper binary and the desktop file;
  OXIGIT/Oxigit/oxigit replaced in 69 tracked files; notices regenerated; `make-icons.sh` run). Then
  `migrate.rs`: `copy_old_settings` in `main` before eframe loads storage (tested on a hand-made Oxigit
  `app.ron` with the real binary: copied byte for byte), `load_settings` falls back to `oxigit_settings`,
  `rename_tools`, and a one-time "Oxigit is now Gitout" prompt (`Settings::old_tools_offered`) that runs core
  `gittools::replace_old_registration` (2 core tests with a scratch global config). `install.sh` removes an
  old `~/.local` Oxigit install (tried with a scratch PREFIX). Release scripts are renamed but not yet run.
- [x] 9.5 Repository (done by Alex before 2026-12-18; `origin` is `h77ps/Gitout`, local folder still `oxigit`) (ask first, outward-facing): rename the GitHub repository `Oxigit` → `Gitout` (GitHub
  redirects the old URLs; update `origin`), optionally the local folder (Claude's project memory is keyed to
  the folder path and would need moving).
- [ ] 9.6 Release: next minor version, release notes saying it was renamed and that settings and git tool
  registration move over by themselves.
- [ ] 9.7 Verify: `grep -ri oxigit` finds only the migration code, its tests and the "formerly" notes; an
  upgrade on each OS keeps settings and recent repositories; difftool/mergetool work after re-registering.

### History: HEAD only (2026-12-21)

- [x] History shows only the history of HEAD by default (`Settings::history_head_only`, on); the "HEAD only"
  button next to "Remote branches" shows every branch. Core `log_with(limit, remotes, head_only)` walks from
  HEAD alone and keeps only the labels of commits it shows (1 core test). Selecting a commit that is not on
  HEAD's history (a branch clicked in the sidebar) shows a notice with "Show all branches", which then scrolls
  to it. Not yet clicked through.
- [x] Clicking another branch in the sidebar (local or remote) makes History follow that branch instead of
  HEAD; clicking the current branch goes back to HEAD. The button then reads "feature only". Core
  `log_with(limit, remotes, only: Option<&str>)`: `None` every branch, `Some("HEAD")` or a full ref one
  history (1 core test). Per tab: `RepoTab::history_branch`, `Action::FollowBranch`, worker
  `Request::FollowBranch` (falls back to HEAD's history when the branch is gone). Checking out the branch
  followed, or deleting it, goes back to HEAD; switching to every branch stops following. Tags still only
  jump to their commit. 3 app tests, one end to end on a real repo.
- [x] (2026-12-28) One local branch's history also walks its upstream while remote branches are shown, so
  after a fetch `origin/main` and the commits to pull appear with "HEAD only" (other remote branches still
  left out; hiding remote branches hides the upstream too). Core test `one_branchs_history_includes_its_upstream`.

### Dialogs fit the window (2026-12-21)
- [x] No dialog is bigger than the window it is in (the squash dialog ran off the bottom, buttons and all).
      `theme::modal` (every modal: the operation dialogs, Clone/Create/register tools, the interactive
      rebase editor, the merge tool's confirmations, the Oxigit prompt) caps the width at the window less a
      12 pt margin and the height at the window; the part in `theme::dialog_body` scrolls, and what comes
      after it (the buttons) is measured and kept in view. `theme::fit_window` does it for Settings and
      About (their content scrolls); HEAD history and Error details, which scroll inside already, get the
      size cap only. 3 tests draw the dialogs at small sizes and 1.0 to 1.5 scale and want everything inside
      the window and the buttons shown; each fails with the old code.

### Settings window in pages (2026-12-22)
- [x] `settings_ui.rs`: a list of pages on the left (Appearance, Changes, Diffs, History, Fetch and pull,
  Worktrees, Editor and tools, Log file), the page's settings on the right, all pages one size so the
  window does not jump; narrower on a small screen. Settings that were only toggles in their views are now
  also here: Changes List/Tree, diff layout and wrap, history current branch / all branches and remote
  branches, the Add worktree mode. Texts that point to Settings name the page. Tests: every page draws
  without changing a setting and at the same size; every page fits 800x480, 1280x720 at 175% and 520x360.

### Add worktree (2026-12-22)
- [x] The Add worktree dialog starts with the mode used last (new branch, existing branch or detached):
  `settings.worktree_mode`, kept when the dialog is submitted (`dialogs::remember_choices`).
- [x] Closing the tab of a linked worktree asks "Remove this worktree?" (`close_worktree.rs`): Remove,
  Keep (only close the tab) or Cancel, and "Remember my choice". `settings.close_worktree` (Ask / Remove /
  Keep) is the remembered answer; Settings > "Closing a worktree's tab" changes it back. A remembered
  Remove still asks when the worktree has changes or untracked files (then Remove forces and says it
  loses them) or is locked (Remove disabled). The removal runs `git worktree remove` from the main
  worktree in a background thread after the tab is gone; a toast reports it and the other tabs refresh.
  Close other tabs closes one tab at a time so each worktree among them asks; Cancel stops it.
- [x] A worktree is opened in a tab once it is made (a relative path is taken from the working folder, as git
  does); not when making it fails.

### A commit's files as a tree (2026-12-29)
- [x] History's commit details and Compare list the changed files flat or as a folder tree. The List/Tree
  switch sits beside "N file(s) changed", and in the History settings page. It is saved in the settings
  (`commit_files_tree`), so it stays across branches, commits and restarts. Folders collapse by a click and
  stay closed from one commit to the next (keyed by path); as a tree there are Expand all and Collapse all.
  Shared code in `views/file_list.rs`, kittest tests; settings round trip test.

### Tab close button inside its tab (2026-12-29)
- [x] A tab's close button sat about as far from its own tab's text as from the next tab, so it looked like it
  belonged to the next one. It now sits inside the tab, after the name, as the pin icon does: an egui
  `Atom::custom` slot in the tab button (`TAB_CLOSE_SIZE`), with the ✕ placed over it, so a click there closes
  rather than selects. Unselected tabs now show their (faint) frame too, so a tab's edges are visible. A
  kittest layout test checks that each tab's ✕ is inside that tab. The ignored `screenshots::tab_strip_shot`
  renders a close-up.

### Faster CI (2026-12-28)
- [x] CI takes about 4 minutes with a warm cache: Linux 1.5, Windows and the Intel Mac about 4 each. The 25-37
  minute runs were cold: the cache key includes the Rust version, and a new stable (1.101.0 on 2026-12-22)
  rebuilt every dependency. CI now pins Rust (`RUST_VERSION` in ci.yml and release.yml, kept in step) and
  builds with `line-tables-only` debug info for a smaller cache. Only master saves caches, to stay under
  GitHub's 10 GB.
- [x] CI tests Windows with MSVC, but the release ships the MinGW cross-build, so CI couldn't catch a crash
  like 0.18.0's. The release workflow's `windows-smoke` job now runs the built `gitout.exe --version` on a
  Windows runner, and publishing waits for it. `--version` (or `-V`) alone prints "Gitout x.y.z" and exits
  without a window (test in main.rs).

### 0.18.0 crashed on Windows: release Rust pinned (2026-12-28)
- [x] 0.18.0 for Windows died before `main` logged anything (0xC0000005 in Event Viewer); 0.17.0 runs. The code
  between them doesn't touch startup, but the release build moved from Rust 1.100.1 to 1.101.0 (released
  2026-12-22) with the runner's MinGW (GCC 10.3). The release workflow now pins Rust 1.100.1. CI stays on
  stable.
- [x] Tried on Windows: local builds of 0.18.0 with Rust 1.100.1 and with 1.101.0, both linked with Fedora's
  MinGW (GCC 16), both start. So the crash needs Rust 1.101 together with the runner's old MinGW.
- [ ] Release 0.18.1 with the pin.
- [ ] To unpin: link the Windows build with a newer MinGW on the runner (or build it on Windows), and run that
  build on Windows first.

### README with screenshots (2026-12-28)
- [x] README rewritten: centred icon, badges, hero screenshot, a short tour (Changes, side by side, merge tool,
  light theme), then the full feature list. Screenshots in `docs/screenshots/`, rendered headlessly by
  `scripts/screenshots/take.sh`: `demo.sh` builds a made-up "tidepool" project (fictional authors), and the
  ignored test `screenshots::readme_screenshots` drives the real app with egui_kittest (wgpu; Mesa's lavapipe
  works) and composites the transparent background over the panel colour. Run it again after UI changes.
- [x] The history's graph column header shows an icon when one or two lanes leave no room for "Graph".

### Mouse back button (2026-12-28)
- [x] The mouse's back button (egui `PointerButton::Extra1`) does what Back does in the diff tool and the merge
  tool (which still asks first when the result is unsaved): `views::mouse_back`. 2 tests. Not yet tried with
  a real mouse.

### Update check and self-update (2026-12-23)
- [x] `update.rs`: `fetch_latest` asks `api.github.com/repos/h77ps/Gitout/releases/latest` (ureq; rustls with the
  ring provider, since aws-lc needs CMake and does not cross-build with MinGW; User-Agent `Gitout/<version>`
  only). `download` gets this platform's archive (`-x86_64-linux.tar.gz`, `-x86_64-windows.zip`,
  `-macos-universal.zip`) and refuses it unless its SHA-256 matches `SHA256SUMS.txt`. `install` unpacks beside the
  running copy, renames the copy to `<name>.old`, moves the new one in (puts the old back if that fails) and
  removes `.old`; Windows cannot remove the running `.exe`, so each start removes a leftover `.old`. On macOS the
  whole `.app` is replaced. Permission denied says to download from the release page.
- [x] `updater.rs`: background check on startup (Settings → Updates, on by default; never in debug builds) and
  Check for updates in About and Settings. The window: release notes, Update and restart, Release page, Skip
  this version (`skipped_version`, still offered by a manual check), Not now; then Restart now, which closes
  Gitout and `main` starts the new copy after settings are saved.
- [x] Tests: versions, release JSON, checksums, installing from tar.gz / zip / .app, a broken archive leaving the
  copy alone, check → download → install against a local HTTP server, the updater's states, and an ignored
  test against the real release (`cargo test -p gitout -- --ignored real_release`: passed on Linux with 0.16.0).
- [ ] Try in the running app on each OS (needs a release newer than the installed one); the macOS swap of a
  signed `.app` and Windows' rename of the running `.exe` are tested only with fake files.

### Changed characters marked in diffs (2026-12-23)
- [x] `textdiff::word_diff` narrows a replaced word to the characters that differ (common start and end
  dropped when they are at least half the shorter word): `count` to `counter` marks `er`, `10` to `12` marks
  `0`/`2`, `alpha` to `omega` stays whole. Used by side by side, the built-in diff tool and now unified.
- [x] Unified view marks them too: `DiffData::new` builds `line_words` (by `(hunk, line)`) from the
  side-by-side pairing, and unified lines are drawn with `sxs::cell_job`.
- [x] Solid mark colours `added_word_bg` / `removed_word_bg` in `DiffColors` (were 30% of the text colour),
  tested to stand out from the line (contrast ≥ 1.35) and keep text readable (≥ 4.5). Not yet looked at in
  the running app.

### Diff text selection and Open in editor (2026-12-22)
- [x] Select text in the diff panes with the mouse (`views/text_select.rs`). The rows are painted and only
  those on screen exist, so a selection is two (row, column) points kept in egui memory per pane, not
  egui's label selection (which drops a selection when an end scrolls away and skips blank lines). A drag
  selects, Shift+click extends, a click or Escape or a press elsewhere clears, dragging past the top or
  bottom scrolls. Side by side, a selection stays on the side it started on. Ctrl+C (when no text field
  has focus) and the row's right-click Copy take the rows' real text, tabs included (they show as four
  spaces); hunk headers are left out. In unified, a click still picks a line for staging; a drag does not.
  Also works in the built-in diff tool, which uses the same side-by-side code.
- [x] Right-click a file (or folder) > Open in editor: in Changes (not for deleted files), conflicts, and
  the file lists of history and compare (the working tree's copy). Uses the existing Editor / IDE setting
  (`{path}` is now the file); the editor runs in the working folder. A file that is gone gives an error toast.

### Logging (2026-12-21)
- [x] One `gitout.log` in the settings folder (`logging.rs`, on the `log` crate already in the build; no
      new crates). Never larger than 10 MB: when a line would pass that, the oldest half is dropped (at a
      line boundary, rewritten in place, so there is never a second file). Logs startup, repos opened, every git command
      (result, time, git's error output when it fails; `user:password@` in URLs hidden), errors shown as
      toasts, panics with a backtrace, and other crates' warnings. `GITOUT_LOG=debug` for more. Git's helper
      modes (askpass, credentials) do not log. Settings > Log file > Show log folder.

### Phase 10: Change groups

Goal: with a setting on (View → Settings → "Change groups", off by default; off, Changes is as before),
working-copy files sort into named groups ("Front end", "Back end", "DB"…) committed one at a time. A file is
in at most one group, by hand (kept in settings per worktree, `Settings::worktree_groups`) or by path rules in
`.gitout-groups` at the worktree root (shareable). Hand placement beats rules; each group's rules can be
switched off (the wand button). Group names are remembered for reuse in any repository
(`Settings::group_names`). Committing a group commits **all** changes in its files, staged or not.

- [x] 10.1 `change_groups.rs`: rules parser, pattern matcher (partial: `web/` folder prefix or substring;
  glob: `*`/`?` in one folder, `**` across, no `/` → file name), `WorktreeGroups` (assign, rename, delete,
  Auto switch, prune of files with no changes), `group()` sorting the status into groups, `GroupEdit` +
  `apply_edits` (the app applies them to settings). 13 tests.
- [x] 10.2 Settings fields, the toggle in the Settings window. 3 tests.
- [x] 10.3 Core `Op::Commit { only }`: `add -A` the files git knows (not a staged rename's old path), then
  `commit -- <paths>`. Undo uses `Mixed` mode, so the index comes back exactly. `tests/group_commit.rs`
  (5 tests, incl. refusal during a merge and undo).
- [x] 10.4 `RepoSnapshot::group_rules`: the rules file is read with the snapshot; the watcher picks up edits.
- [x] 10.5 Changes view (first done as sections, then on 2026-12-21 changed to tabs at Alex's request): a
  tab strip like the repository tabs. "Changes" (fixed, first) lists every file as before, each tagged with
  its group, and commits the staged files. A tab per group (count; wand/hand icon for rule groups) shows its
  unstaged and staged files, and the commit button commits that group. Drag tabs to reorder
  (`GroupEdit::Reorder`, rule groups too), right-click Move left/right, × or middle-click deletes a group made
  here (rule groups have none), + makes a group (from the picked files, if any) and shows its tab. Files:
  Ctrl/Shift+click picks, Ctrl+A all, Esc none; drag picked files onto a tab ("Changes": out of their group);
  "Move to group ▸" / "New group…" / "Remove from group" on files and folders. Every rule group is a tab, files
  or not. Dialogs: new group (with used names), rename, rules editor. 4 view tests, 1 dialog test.
- [x] 10.6 `scripts/try/groups.sh`.
- [x] 10.6c The tab strip goes across the whole view, above the file lists and the diff (it was inside the
      file list panel, with too little width). Its right-to-left part sits in a `ui.horizontal` row: on its
      own, in a top-level panel, it centred itself in the panel's height and the panel grew 3 px every frame
      until it filled the window. 1 test draws 30 frames; it fails with the old layout and without the row.
- [x] 10.6b A Rules button at the right of the tab strip (outside its scroll area) opens the rules editor;
      its hover says whether the file exists and what groups it has. With no file the editor starts from a
      commented-out template (how the file works, example groups), saved as is it makes a file with no groups,
      and a line under the editor names the groups
      the text defines as you type (`RULES_EXAMPLE`, `rules_summary`, `rules_save`; 5 tests, one saving the template on a real repo).
- [ ] 10.7 Click through it (item 2 in Next up): the tabs (switch, drag, ×, +), dragging files onto tabs, the
  picks, By rules, committing a group and undo.

## Verification
- [x] **Core integration tests** (`crates/gitout-core/tests/`, 77 tests): hunk/line staging, ff vs no-ff vs
  squash merge, conflict resolve/continue/abort, rebase incl. conflicts/skip/autostash, interactive rebase
  (reorder + squash + reword + drop, fixup, edit stop, from root), reset modes, revert, cherry-pick, stash round
  trip, tags, worktree add/remove/prune (including from a remote branch, fetched when missing), compare (ahead/behind, three-dot diff, unrelated histories), external diff/merge tools via fake tools in git config, push/fetch/force-with-lease against a local bare remote.
- [x] **Graph unit tests:** linear, branch/merge, octopus.
- [x] **App unit tests** (87): theme, settings, editor launch, side-by-side rows, diff tool navigation, merge state, merge view, branch order, dialogs, file tree, rebase editor, compare view/state, worker, watcher, highlighting, utilities.
- [~] **Manual end-to-end** (launch + live refresh verified; click-through pending) with `cargo run -p gitout` on a real repo: branch, commit, merge with a conflict,
  interactive rebase, add a worktree, push to a local bare remote, then run the same commands in a terminal and
  confirm the UI refreshes on its own.
- [x] **Local gates** (fmt, clippy `-D warnings`, tests) pass on Linux.
