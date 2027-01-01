#!/bin/bash
# Builds the packages of this folder and runs all tests of the data model. With `faults`, the
# planted ones are in it.
cd "$(dirname "$0")/.." || exit 1
export MISE_TRUSTED_CONFIG_PATHS="$PWD" PATH="$HOME/.local/share/mise/shims:$PATH"
if [ "$1" = faults ]; then
  patch -p1 < probe/faults.patch || exit 1
fi
bun install --frozen-lockfile > probe/install.txt 2>&1 || { tail -15 probe/install.txt; exit 1; }
bun run build:packages > probe/build.txt 2>&1 || { tail -40 probe/build.txt; exit 1; }
bun test packages/xlsx/test/data-model.test.ts packages/xlsx/test/excel-model-pivot.test.ts \
  packages/core/test/stored-tables.test.ts packages/core/test/data-model.test.ts > probe/tests.txt 2>&1
grep -vE '^\(pass\)' probe/tests.txt | tail -170
