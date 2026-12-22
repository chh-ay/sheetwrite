#!/bin/bash
# Engine tests by filter, the wasm build, its Brotli size, and core tests; run inside a checkout.
bun install --frozen-lockfile >/dev/null 2>&1
for t in formula_rewrite cell_move formula_text; do cargo test --manifest-path crates/engine/Cargo.toml "$t" 2>&1 | awk '/^error|panicked|left:|right:|FAILED|test result: .* [1-9][0-9]* passed/' | awk 'NR<12'; done
(cd packages/wasm && bun run build >/tmp/remote-wasm.log 2>&1); echo "wasm $?"
bun -e 'const z=require("zlib"),f=require("fs"),b=f.readFileSync("packages/wasm/pkg/sheetwrite_wasm_bg.wasm");console.log("primary",b.length,"brotli",z.brotliCompressSync(b,{params:{[z.constants.BROTLI_PARAM_QUALITY]:11,[z.constants.BROTLI_PARAM_LGWIN]:24}}).length)'
bun run --filter '@sheetwrite/core' generate >/dev/null 2>&1
for t in a1 undo-past-peer-edits history-steps history offline-sync unloaded-cells rebase data-validation conditional-format move-axis store history-restore; do f=packages/core/test/$t.test.ts; [ -f $f ] && echo "$t: $(bun test --timeout 60000 $f 2>&1 | awk '/\(fail\)|error:|^ *[0-9]+ (pass|fail)/{printf "%s; ",$0}')"; done
