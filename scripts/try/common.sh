# Shared setup for the try-out scripts; sourced, not run.
#
# Everything lives under $TRY_DIR (default /tmp/oxigit-try). Git and Oxigit are pointed at scratch
# configuration there, so your ~/.gitconfig and your Oxigit settings and recent repositories are
# never touched:
#   GIT_CONFIG_GLOBAL    a scratch global git config (identity, local submodule URLs allowed)
#   XDG_DATA_HOME/...    Oxigit's settings, per scenario
# Set OXIGIT=/path/to/oxigit to try a specific build (for example a release archive);
# otherwise the release build of this checkout is built and used.
# Set NO_LAUNCH=1 to only build the repositories.
set -euo pipefail

TRY_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
OXIGIT_SRC=$(cd "$TRY_HERE/../.." && pwd)
TRY_DIR=${TRY_DIR:-${TMPDIR:-/tmp}/oxigit-try}
mkdir -p "$TRY_DIR"

export GIT_CONFIG_GLOBAL="$TRY_DIR/gitconfig"
export GIT_CONFIG_NOSYSTEM=1
export GIT_EDITOR=:
if [ ! -f "$GIT_CONFIG_GLOBAL" ]; then
    git config --global user.name "Oxigit Tester"
    git config --global user.email "tester@example.com"
    git config --global init.defaultBranch main
    git config --global commit.gpgsign false
    git config --global core.autocrlf false
    # the submodule scenario uses local folders as submodule URLs, which git refuses by default
    git config --global protocol.file.allow always
fi

# Starts a scenario: a fresh folder $TRY_DIR/<name>, with Oxigit's settings kept inside it.
scenario() {
    SCENARIO_DIR="$TRY_DIR/$1"
    rm -rf "$SCENARIO_DIR"
    mkdir -p "$SCENARIO_DIR"
    export XDG_DATA_HOME="$SCENARIO_DIR/.oxigit-data"
    export XDG_CONFIG_HOME="$SCENARIO_DIR/.oxigit-config"
    cd "$SCENARIO_DIR"
}

# new_repo <dir>: an empty repository on main.
new_repo() {
    git init -q -b main "$1"
}

# commit_all <dir> <message>
commit_all() {
    git -C "$1" add -A
    git -C "$1" commit -q -m "$2"
}

# write <file> <content...>: writes the lines given, creating folders.
write() {
    local f=$1
    shift
    mkdir -p "$(dirname "$f")"
    printf '%s\n' "$@" > "$f"
}

oxigit_bin() {
    if [ -n "${OXIGIT:-}" ]; then
        echo "$OXIGIT"
    else
        echo "Building Oxigit (release)…" >&2
        (cd "$OXIGIT_SRC" && cargo build --release -q -p oxigit) >&2
        echo "$OXIGIT_SRC/target/release/oxigit"
    fi
}

# notes <text>: what to try, printed before launching.
notes() {
    echo
    echo "=== $(basename "$SCENARIO_DIR") ==="
    cat
    echo
    echo "Repositories are in $SCENARIO_DIR (rerun the script to start over)."
    echo
}

# launch <repo>...: opens Oxigit on the repositories and waits for it to close.
launch() {
    local bin
    bin=$(oxigit_bin)
    if [ -n "${NO_LAUNCH:-}" ]; then
        echo "NO_LAUNCH set; would run: $bin $*"
        return
    fi
    "$bin" "$@"
}
