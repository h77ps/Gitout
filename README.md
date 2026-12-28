<div align="center">

<img src="packaging/icon/gitout.svg" width="88" alt="Gitout icon">

# Gitout

**A fast, native Git client for Linux, Windows and macOS.**

[![CI](https://github.com/h77ps/Gitout/actions/workflows/ci.yml/badge.svg)](https://github.com/h77ps/Gitout/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/h77ps/Gitout?label=release)](https://github.com/h77ps/Gitout/releases/latest)
[![License: MIT or Apache-2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)](#license)

[Download](https://github.com/h77ps/Gitout/releases/latest) · [Features](#features) · [Install](#install) ·
[Building](#building)

<img src="docs/screenshots/history.png" alt="Gitout's history view: a commit graph with branches, tags and the remote branch, a commit's details and its diff">

</div>

Gitout is a desktop Git client written in Rust with [egui](https://github.com/emilk/egui). It reads
repositories with libgit2 and makes every change through your installed `git`, so hooks, credential
helpers, signing and config behave exactly as they do in a terminal. There is no account and no
telemetry; the only thing it asks the internet is whether a newer Gitout was released.

- **Quick to start, quick to use:** one self-contained binary, a tab per repository, live refresh as files
  change.
- **Stage exactly what you mean:** by file, hunk or single line, with the changed characters marked.
- **Undo for almost everything:** commits, merges, rebases, resets, discards and more, checked first so it
  never drops later work.
- **Built-in diff and merge tools,** also usable as git's `difftool` and `mergetool`.

## A quick tour

### Changes, down to the line

Stage, unstage or discard a file, a hunk or single lines. Within a changed line, the characters that
changed are marked, so `0.6` → `0.65` is obvious at a glance. Write the message and commit, or amend.

<img src="docs/screenshots/changes.png" alt="The Changes view: unstaged and staged files, a diff with hunk buttons and the commit box">

### Side by side

The same diffs side by side, removed and added lines paired up, with syntax highlighting for most
languages.

<img src="docs/screenshots/side-by-side.png" alt="A side-by-side diff of a JavaScript file">

### Three-way merge tool

Resolve conflicts with ours, the result and theirs next to each other: take a side per conflict, or edit the
result. Gitout can also be git's `mergetool` from the command line.

<img src="docs/screenshots/merge.png" alt="The merge tool on a conflicted file during a merge">

### Light or dark

History shows the current branch by default, with its remote branch, so commits to pull are right there;
one click shows every branch.

<img src="docs/screenshots/light.png" alt="The history view in the light theme, showing the current branch and the two commits on origin/main to pull">

## Features

**Everyday work**
- Open, clone or init repositories, each in its own tab (pin tabs, drag to reorder); live refresh when the
  repository changes on disk, including from a terminal
- Changes as a list or a folder tree; stage, unstage and discard by file, hunk or single line
- **Change groups** (optional, Settings → Changes): a tab per group of changes, such as "Front end", "Back
  end" and "DB", committed one at a time. Put files in a group by hand (drag them onto its tab) or by path
  rules in a `.gitout-groups` file you can commit and share
- Commit, amend and sign-off (signing follows your git config); **uncommit** the last commit, its changes
  back as staged files
- History with a commit graph, search by message, author or SHA, commit details and diffs. It shows the
  current branch and its remote branch by default; click another branch in the sidebar to show its history
  instead, or show every branch
- Diffs unified or side by side, with syntax highlighting and the characters that changed within a line
  marked; select text with the mouse and copy it

**Branches and the sidebar**
- Branches, remotes, tags, stashes, worktrees and submodules in one sidebar, with a filter and **Collapse
  all / Expand all**
- The current branch first, then favorites, then the rest **most recently used first**
- Pick several branches with Ctrl/Cmd+click or Shift+click and delete them at once
- Create, check out (a dirty tree offers to stash or carry the changes), rename, delete, set upstream; check
  out remote branches as tracking branches
- Compare any branch, tag or commit with HEAD: commits ahead and behind, and the diff

**History editing**
- Merge (fast-forward, no-ff, ff-only, squash), rebase with autostash, and an interactive rebase editor
  (drag to reorder, reword, squash, fixup, drop, edit)
- Squash a run of your commits into one, cherry-pick one or many, revert (merges too), reset soft / mixed /
  hard
- Conflicts: take ours or theirs per file, or resolve in the built-in three-way merge tool or your own; an
  in-progress banner with continue, skip and abort

**Undo**
- **Undo and redo** (toolbar, Ctrl+Z / Ctrl+Shift+Z, or the Undo button on each message) for commits,
  amends, merges, rebases, squashes, cherry-picks, reverts, pulls, resets, checkouts, branch and tag
  changes, stashes and discards. Discarded files come back too: Gitout saves a copy before anything that
  throws work away
- Undo checks first and refuses, saying why, when something has changed since
- **HEAD history** (git's reflog): every place HEAD has been, to reset to or branch from any of them

**Remotes and more**
- Fetch, pull (rebase by default, or merge) and push, with force-with-lease or force offered when a push is
  refused; a credentials prompt for HTTPS and SSH
- Stashes (with message, untracked files, keep index), tags (lightweight and annotated), remotes, worktrees
  (add, remove, lock, prune, open in a tab; closing a worktree's tab offers to remove it) and submodules
  (add, remove, update, update to latest)
- A built-in **terminal** in the repository's folder, with several tabs and your choice of shell
- Built-in side-by-side diff and three-way merge tools, also usable as git's `difftool` and `mergetool`, or
  your own external tools
- A panel listing every git command Gitout ran, with its output
- Open the folder, or any file (right-click it), in your editor or IDE (Settings → Editor and tools)
- Dark and light themes, zoom; a log file, `gitout.log`, never larger than 10 MB
- Tells you when a new version is out, and updates itself

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Ctrl+Shift+G / Ctrl+H / Ctrl+\` | Changes / History / Terminal (Ctrl+\` again goes back) |
| Ctrl+1 / Ctrl+2 / Ctrl+3 | Changes / History / Terminal |
| Ctrl+Z / Ctrl+Shift+Z (or Ctrl+Y) | Undo / redo |
| Ctrl+Enter | Commit |
| F5 or Ctrl+R | Refresh |
| Ctrl+O / Ctrl+W / Ctrl+Tab | Open repository / close tab / next tab |
| Ctrl+L | Git commands panel |
| Ctrl+Shift+E | Open the folder in your editor |
| Mouse back button | Back, out of the diff or merge tool |

On macOS use Cmd for Ctrl, except in the three view keys at the top, which use the Control key (Cmd+H and
Cmd+\` belong to macOS).

## Install

Gitout needs `git` 2.30 or newer on your `PATH`. Download the archive for your platform from the
[latest release](https://github.com/h77ps/Gitout/releases/latest) and unpack it.

**Linux:** run `./gitout`, or install it for your user with `./install.sh` (copies the binary, icon and
menu entry into `~/.local`). Release binaries are built on Ubuntu 22.04 and need glibc 2.35 or newer; on
older distributions, build from source.

**Windows:** unzip and run `gitout.exe`. It is not code-signed, so SmartScreen may ask for confirmation the
first time.

**macOS:** unzip and move `Gitout.app` to Applications. It is not notarized: the first time, right-click the
app and choose **Open**. From a terminal, run `/Applications/Gitout.app/Contents/MacOS/gitout`.

Pass repository paths as arguments to open them in tabs: `gitout ~/src/project`.

**Updates:** when it starts, Gitout asks GitHub whether a newer version was released (turn this off in
Settings → Updates), and Help → About Gitout has **Check for updates**. If there is one, **Update and
restart** downloads it, checks it against the release's `SHA256SUMS.txt` and replaces the running copy: the
binary on Linux and Windows, the whole `Gitout.app` on macOS. Gitout needs to be allowed to change the folder
it is in; otherwise download the new version from the release page.

<details>
<summary><b>Upgrading from Oxigit</b> (Gitout's old name)</summary>

Install Gitout as above. On its first start it copies your Oxigit settings (open tabs, recent repositories,
preferences), and if git is set up to use Oxigit as its diff or merge tool, it offers to switch that to
Gitout. Then remove the old program; on Linux, `./install.sh` already removes an Oxigit install from
`~/.local`.

</details>

## Building

```sh
cargo build --release -p gitout          # binary at target/release/gitout
cargo test --workspace
```

Release archives: `scripts/release.sh` builds the Linux and Windows archives into `dist/` on Linux
(Windows needs `mingw64-gcc`), and `scripts/release-macos.sh` builds the macOS app on a Mac. The
screenshots above are rendered by `scripts/screenshots/take.sh`, from a made-up demo project.

## Credits

Created by Alexander Tsanoff. Gitout is built on these open-source projects, among others:

- [Git](https://git-scm.com), which Gitout runs for every write operation (not bundled)
- [libgit2](https://libgit2.org) and [git2-rs](https://github.com/rust-lang/git2-rs) for reading repositories
- [egui and eframe](https://github.com/emilk/egui) for the user interface
- [syntect](https://github.com/trishume/syntect) for syntax highlighting
- [notify](https://github.com/notify-rs/notify) for file watching, [rfd](https://github.com/PolyMeilex/rfd) for file dialogs
- [Phosphor Icons](https://phosphoricons.com) (MIT), via [egui-phosphor](https://github.com/amPerl/egui-phosphor)
- [Inter](https://rsms.me/inter/) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/) fonts (SIL Open Font
  License 1.1). The bundled copies are subset to remove private-use glyphs.

[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) lists every component compiled into Gitout with its
license text. It is generated by `scripts/third_party_notices.py` and ships with every release.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at
your option.
