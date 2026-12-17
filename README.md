# Oxigit

A fast, native Git client for Linux, Windows and macOS, written in Rust with egui.

Oxigit reads repositories with libgit2 and makes every change through your installed `git`, so hooks,
credential helpers, signing and config behave exactly as they do in a terminal.

## Features

- Working copy: stage, unstage and discard by file, hunk or line; commit, amend, sign-off
- History with a commit graph, search, commit details and diffs; multi-select to cherry-pick
- Branches, remotes, tags, stashes and worktrees in one sidebar
- Merge (ff / no-ff / squash) with conflict resolution, rebase, interactive rebase editor
- Reset, revert, cherry-pick, compare any ref with HEAD
- Fetch, pull and push with a credentials prompt; live refresh when the repository changes on disk
- External diff and merge tools, command log of every git call

## Requirements

`git` 2.30 or newer on your `PATH`.

## Install

Download the archive for your platform and unpack it.

**Linux:** run `./oxigit`, or install it for your user with
`./install.sh` (copies the binary, icon and menu entry into `~/.local`).
The release binary is built on Fedora 45 and needs glibc 2.44 or newer; on older distributions, build from source.

**Windows:** unzip and run `oxigit.exe`. It is not code-signed, so SmartScreen may ask for confirmation the
first time.

**macOS:** unzip and move `Oxigit.app` to Applications. It is not notarized: the first time, right-click the
app and choose **Open**. From a terminal, run `/Applications/Oxigit.app/Contents/MacOS/oxigit`.

Pass repository paths as arguments to open them in tabs: `oxigit ~/src/project`.

## Building

```sh
cargo build --release -p oxigit          # binary at target/release/oxigit
cargo test --workspace
```

Release archives: `scripts/release.sh` builds the Linux and Windows archives into `dist/` on Linux
(Windows needs `mingw64-gcc`), and `scripts/release-macos.sh` builds the macOS app on a Mac.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at
your option.
