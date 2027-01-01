#!/bin/bash
# The tests and probes of the data model as they are, then with one fault at a time.
cd "$(dirname "$0")/.." || exit 1
save=crates/engine/src/files/xlsx/data_model/save.rs
old=crates/engine/src/files/xlsx/data_model/save/old_model.rs
sources=crates/xlsx/src/data_model/table_sources.rs
export PROBE_MODELS="$HOME/review-2467-models"
run() {
  cargo test -p sheetwrite-engine -p sheetwrite-xlsx --lib --no-fail-fast data_model -- "$@" 2>&1
}

echo "== as it is"
run --nocapture | grep -aoE '^error.*|(O1|E2) .*|R1 [^:]*: (BUILD|table|rel|meas|told).*|R1 \{.*|FAILED.*|test result.*'

fault() {
  local what=$1 file=$2 change=$3
  cp "$file" /tmp/long-keys.whole
  sed -i "$change" "$file"
  if cmp -s "$file" /tmp/long-keys.whole; then
    echo "== $what: NOT PLANTED"
    return
  fi
  echo "== $what"
  run --skip probe | grep -aE '^error|FAILED|test result'
  cp /tmp/long-keys.whole "$file"
  touch "$file"
}
fault "keys joined only by the foreign key" "$save" 's/group.contains(&primary) || group.contains(&foreign)/group.contains(\&foreign)/'
fault "scaled numbers are never long" "$old" 's/(i64::from(\*id) + base).unsigned_abs() > EXACT_MAX/(i64::from(*id) + base).unsigned_abs() == u64::MAX/'
fault "the rest of the group isn't asked for long numbers" "$save" 's/^        keys.extend(others.filter.*$/        drop(others);/'
fault "a part of a query isn't counted" "$sources" 's/leave_out(left_out, LeftOut::QuerySelection);/_ = (LeftOut::QuerySelection, leave_out, \&left_out);/'
