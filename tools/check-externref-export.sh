#!/usr/bin/env bash
# Fail when `__wbindgen_externrefs` is not an externref table: the bundle would crash with
# "WebAssembly.Table.grow(): failed to grow table".
# Usage: ./tools/check-externref-export.sh <file.wasm>...
set -euo pipefail

if [ $# -eq 0 ]; then
  echo "usage: $0 <file.wasm>..." >&2
  exit 2
fi

status=0
for wasm in "$@"; do
  skeleton="$(wasm-tools print --skeleton "$wasm")"
  index="$(sed -n 's/.*(export "__wbindgen_externrefs" (table \([0-9]*\))).*/\1/p' <<<"$skeleton")"
  if [ -z "$index" ]; then
    echo "error: $wasm exports no __wbindgen_externrefs table" >&2
    status=1
  elif ! grep -Eq "\(table \(;${index};\) [0-9 ]*externref\)" <<<"$skeleton"; then
    echo "error: $wasm exports table ${index} as __wbindgen_externrefs, which is not an externref table" >&2
    status=1
  else
    echo "ok: $wasm exports externref table ${index}"
  fi
done
exit "$status"
