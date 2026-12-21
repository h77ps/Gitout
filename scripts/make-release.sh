#!/usr/bin/env bash
# Makes a release in one go: bumps the version, runs the checks, builds the archives into dist/,
# verifies them, then commits and tags.
#
# Usage: scripts/make-release.sh [minor|patch|major|X.Y.Z] [--dry-run] [--allow-empty] [--no-archives]
#                                [--skip-checks]
#   minor (the default), patch, major   bump that part of the current version
#   X.Y.Z                               use exactly this version
#   --dry-run                           check and show what would happen; change nothing
#   --allow-empty                       release even if nothing was committed since the last tag
#   --no-archives                       skip building dist/ (the GitHub release workflow builds them)
#   --skip-checks                       skip clippy and the tests (CI passed on this commit already)
#
# The working tree must be clean. If a check or the build fails, nothing is committed or tagged;
# the version bump is left in the working tree (undo it with: git checkout -- .).
# Pushing the tag afterwards publishes it: GitHub builds Linux, Windows and macOS archives and creates the
# release (.github/workflows/release.yml). The archives built here in dist/ are for trying locally.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
    sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
    exit "${1:-0}"
}

bump=minor
dry_run=
allow_empty=
archives_too=1
checks=1
for arg in "$@"; do
    case $arg in
        --dry-run) dry_run=1 ;;
        --allow-empty) allow_empty=1 ;;
        --no-archives) archives_too= ;;
        --skip-checks) checks= ;;
        -h | --help) usage ;;
        major | minor | patch) bump=$arg ;;
        [0-9]*.[0-9]*.[0-9]*) bump=$arg ;;
        *)
            echo "Unknown argument: $arg" >&2
            usage 2
            ;;
    esac
done

fail() {
    echo "error: $*" >&2
    if [ -n "${bumped:-}" ]; then
        echo "Release stopped: nothing was committed or tagged. Undo the version bump with: git checkout -- ." >&2
    fi
    exit 1
}

current=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ $current =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]] || fail "cannot read the version in Cargo.toml (found '$current')"
major=${BASH_REMATCH[1]} minor=${BASH_REMATCH[2]} patch=${BASH_REMATCH[3]}
case $bump in
    major) next="$((major + 1)).0.0" ;;
    minor) next="$major.$((minor + 1)).0" ;;
    patch) next="$major.$minor.$((patch + 1))" ;;
    *) next=$bump ;;
esac
[[ $next =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "'$next' is not a version like 1.2.3"
[ "$next" != "$current" ] || fail "the version is already $current"
tag="v$next"

# --- checks before changing anything ---
[ -z "$(git status --porcelain)" ] || fail "the working tree has uncommitted changes: commit or stash them first"
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
    fail "tag $tag already exists"
fi
last_tag=$(git describe --tags --abbrev=0 2>/dev/null || true)
if [ -n "$last_tag" ] && [ -z "$allow_empty" ]; then
    new_commits=$(git rev-list --count "$last_tag"..HEAD)
    [ "$new_commits" -gt 0 ] || fail "nothing was committed since $last_tag (use --allow-empty to release anyway)"
fi

echo "Release $current -> $next (tag $tag)"
[ -n "$last_tag" ] && echo "Commits since $last_tag:" && git log --oneline "$last_tag"..HEAD | sed 's/^/  /'
if [ -n "$dry_run" ]; then
    echo "Dry run: nothing changed."
    exit 0
fi

trap 'echo; echo "Release stopped: nothing was committed or tagged. Undo the version bump with: git checkout -- ." >&2' ERR

# --- bump the version: workspace, core crate, the app's dependency on core, the lock file ---
step() { echo; echo "== $* =="; }
step "Version $next"
bumped=1
sed -i "0,/^version = \"$current\"/s//version = \"$next\"/" Cargo.toml
sed -i "0,/^version = \"$current\"/s//version = \"$next\"/" crates/gitout-core/Cargo.toml
sed -i "s/^gitout-core = { version = \"$current\"/gitout-core = { version = \"$next\"/" crates/gitout-app/Cargo.toml
cargo update --workspace --quiet
for f in Cargo.toml crates/gitout-core/Cargo.toml crates/gitout-app/Cargo.toml; do
    grep -q "\"$next\"" "$f" || fail "the version in $f was not updated"
done
# PLAN.md notes which releases were made
today=$(date +%Y-%m-%d)
if grep -q '(v0\.1\.0 to v[0-9.]* done on [0-9-]*)' PLAN.md; then
    sed -i "s/(v0\.1\.0 to v[0-9.]* done on [0-9-]*)/(v0.1.0 to v$next done on $today)/" PLAN.md
fi

# --- the same checks as before every commit ---
step "Format, lints, tests"
cargo fmt --check
if [ -n "$checks" ]; then
    cargo clippy --workspace --all-targets --quiet -- -D warnings
    cargo test --workspace --quiet
else
    echo "Skipping clippy and the tests (--skip-checks: CI passed on this commit)"
fi

# --- archives ---
archives=()
if [ -n "$archives_too" ]; then
    step "Archives"
    scripts/release.sh
    archives=(dist/gitout-"$next"-*)
    [ -e "${archives[0]}" ] || fail "no archives for $next in dist/"
    (cd dist && sha256sum --check --ignore-missing --quiet SHA256SUMS.txt) || fail "checksums in dist/SHA256SUMS.txt do not match"
    # (list first, then search: piping into grep -q can end the listing early, which pipefail counts as a failure)
    for a in "${archives[@]}"; do
        case $a in
            *.tar.gz) listing=$(tar -tzf "$a") && grep -q '/gitout$' <<<"$listing" || fail "$a has no gitout binary" ;;
            *.zip) listing=$(unzip -Z1 "$a") && grep -q '/gitout.exe$' <<<"$listing" || fail "$a has no gitout.exe" ;;
        esac
    done
fi

# --- commit and tag ---
step "Commit and tag"
git add -A
git commit --quiet -m "Release $next"
git tag "$tag"
trap - ERR

echo
echo "Released $next ($(git rev-parse --short HEAD), tag $tag):"
for a in "${archives[@]+"${archives[@]}"}"; do
    printf '  %s  %s\n' "$(du -h "$a" | cut -f1)" "$a"
done
echo "To publish: git push origin HEAD $tag"
echo "  GitHub then builds Linux, Windows and macOS and creates the release (.github/workflows/release.yml)."
