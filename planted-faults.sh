#!/usr/bin/env bash
# 1. Switches off one new rule of the objects at a time and says which tests notice it.
#    Good: "none" has 0 failed, and every other line has at least 1.
# 2. Prints what the probes did (probes.txt).
# 3. Random stories over all edits of objects (stories.txt). Good: 0 kinds of faults.
out=planted-faults.txt
git rev-parse HEAD > "$out"
if ! SHAPE_FAULT=none cargo test -p sheetwrite-engine --lib --no-run > build.log 2>&1; then
  echo "The stories don't compile, so they are left out:" | tee -a "$out"
  grep -A6 '^error' build.log | head -40 | tee -a "$out"
  sed -i '/^mod object_stories;$/d' crates/engine/src/workbook/tests.rs
fi
for fault in none whole-object their-field-lost nobody-gives-way range-permission not-together entry-comes-back asks-all-cells two-rules outside-sheet merge-stays-small patch-torn; do
  log="planted-$fault.log"
  SHAPE_FAULT=$fault cargo test -p sheetwrite-document -p sheetwrite-engine --lib --no-fail-fast > "$log" 2>&1
  if ! grep -q '^test result' "$log"; then
    echo "NOTHING RAN for $fault" | tee -a "$out"
    grep -A6 '^error' "$log" | head -30 | tee -a "$out"
    exit 1
  fi
  failed=$(grep '^test .*FAILED$' "$log")
  echo "FAULT $fault: $(grep -c . <<< "$failed") failed; $(grep '^test result' "$log" | grep -oP '\d+ passed' | tr '\n' ' ')" | tee -a "$out"
  head -5 <<< "$failed" | tee -a "$out"
done
SHAPE_FAULT=none cargo test -p sheetwrite-engine --lib shape_ -- --nocapture --test-threads=1 2>&1 | grep PROBE > probes.txt
STORY_FIRST=1 STORY_COUNT=20000 SHAPE_FAULT=none cargo test -p sheetwrite-engine --lib object_stories -- --nocapture > stories.txt 2>&1
grep 'STORIES.*kinds\|^test result\|panicked' stories.txt | tee -a "$out"
