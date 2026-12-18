#!/usr/bin/env bash
# Deletes everything the try-out scripts made.
TRY_DIR=${TRY_DIR:-${TMPDIR:-/tmp}/gitout-try}
rm -rf "$TRY_DIR"
echo "Removed $TRY_DIR"
