#!/bin/bash
# One fault at a time in the rules for names, tables and locks. Each has to fail a test.
cd "$(dirname "$0")/.." || exit 1
document=crates/document/src/document.rs
opened=crates/document/src/edits/locks/opened_cells.rs
rewrite=crates/engine/src/formula_rewrite.rs
import=crates/engine/src/formula_xlsx.rs
fault() {
  local what=$1 file=$2 change=$3
  cp "$file" /tmp/name-faults.whole
  sed -i "$change" "$file"
  if cmp -s "$file" /tmp/name-faults.whole; then
    echo "== $what: NOT PLANTED"
    return
  fi
  echo "== $what"
  cargo test -p sheetwrite-engine -p sheetwrite-document --lib --no-fail-fast -- --skip probe 2>&1 |
    grep -aE '^error(\[|:)|FAILED|test result'
  cp /tmp/name-faults.whole "$file"
  touch "$file"
}
fault "a table that changes isn't asked about" "$document" 's/ObjectType::DefinedName | ObjectType::Table))/ObjectType::DefinedName))/'
fault "a change of single fields isn't asked about" "$document" 's/^            \.chain(in_fields)$/            .chain(in_fields.take(0))/'
fault "an undone name isn't asked about" "$opened" 's/if workbook.closes_cells() \&\& objects.any/if false \&\& objects.any/'
fault "a name that changes together with a write" "$opened" 's/kept.can_open |= change_what_formulas_read(&changes);/_ = change_what_formulas_read(\&changes);/'
fault "a LAMBDA's unused parameter doesn't count" "$rewrite" 's/^    is_parameter || ast.any_child/    _ = is_parameter; ast.any_child/'
fault "the import takes every [] off" "$import" 's/bare_table_at(tokens, index).filter(|_| !is_variable(index))/bare_table_at(tokens, index).filter(|_| { _ = is_variable(index); true })/'
