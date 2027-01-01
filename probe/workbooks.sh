#!/bin/bash
# Builds the packages of this folder and opens, saves and opens again every workbook of the list.
# The result is probe/workbooks.jsonl. Both builds share one folder for Cargo.
cd "$(dirname "$0")/.." || exit 1
export MISE_TRUSTED_CONFIG_PATHS="$PWD" PATH="$HOME/.local/share/mise/shims:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/review-2416-target"
bun install --frozen-lockfile > probe/install.txt 2>&1 || { tail -15 probe/install.txt; exit 1; }
bun run build:packages > probe/build.txt 2>&1 || { tail -40 probe/build.txt; exit 1; }
time bun probe/compare-workbooks.ts "$HOME/host-relay-copies/review-2416-books-51b35b7f/files" probe/workbooks.jsonl
wc -l probe/workbooks.jsonl
