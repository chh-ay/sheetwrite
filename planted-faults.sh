#!/usr/bin/env bash
# Switches off one new rule of the objects at a time and says which tests notice it.
# Good: "none" has 0 failed, and every other line has at least 1.
out=planted-faults.txt
git rev-parse HEAD > "$out"
for fault in none whole-object their-field-lost nobody-gives-way range-permission not-together entry-comes-back asks-all-cells two-rules outside-sheet merge-stays-small patch-torn; do
  log="planted-$fault.log"
  SHAPE_FAULT=$fault cargo test -p sheetwrite-document -p sheetwrite-engine --lib --no-fail-fast > "$log" 2>&1
  if ! grep -q '^test result' "$log"; then
    echo "NOTHING RAN for $fault" | tee -a "$out"
    grep -A6 '^error' "$log" | head -30 | tee -a "$out"
    exit 1
  fi
  failed=$(grep '^test .*FAILED$' "$log")
  echo "FAULT $fault: $(grep -c . <<< "$failed") failed of $(grep '^test result' "$log" | grep -oP '\d+ passed' | tr '\n' ' ')" | tee -a "$out"
  head -5 <<< "$failed" | tee -a "$out"
done
SHAPE_FAULT=none cargo test -p sheetwrite-engine --lib shape_ -- --nocapture --test-threads=1 2>&1 | grep PROBE | tee probes.txt
