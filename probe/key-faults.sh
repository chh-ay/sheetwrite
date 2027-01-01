#!/bin/bash
# Joins groups of keys by only one of a relationship's two ends. The tests of the data model have
# to fail each time.
cd "$(dirname "$0")/.." || exit 1
file=crates/engine/src/files/xlsx/data_model/save.rs
cp "$file" probe/save.rs.whole
run() {
  cargo test -p sheetwrite-engine --lib --no-fail-fast data_model -- --skip probes 2>&1 |
    grep -aE '^error|FAILED|test result'
}
echo "== as it is"; run
for end in primary foreign; do
  cp probe/save.rs.whole "$file"
  sed -i "s/let is_joined = group.contains(&primary) || group.contains(&foreign);/let is_joined = group.contains(\&$end);/" "$file"
  echo "== joined only by the $end key:"; grep -n 'let is_joined' "$file"
  run
done
cp probe/save.rs.whole "$file"
rm probe/save.rs.whole
