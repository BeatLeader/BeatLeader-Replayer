#!/usr/bin/env bash
# Production web build: the release wasm, then binaryen's wasm-opt -O3 over it (off in wasm-pack's own build:
# ~85 s more per build). wasm-opt 117 (wasm-pack's cached copy) rejects rustc's wasm32 output without these features.
#   tools/wasm-opt.sh [out dir, default site/src/app/pkg]   build + optimize
#   tools/wasm-opt.sh --only <in.wasm> <out.wasm>           optimize an existing build
set -euo pipefail
cd "$(dirname "$0")/.."

find_wasm_opt() {
	# wasm-pack's cache: Windows, Linux, macOS
	for c in "${WASM_OPT:-}" "$(command -v wasm-opt 2>/dev/null || true)" "$HOME"/AppData/Local/.wasm-pack/wasm-opt-*/bin/wasm-opt.exe \
		"$HOME"/.cache/.wasm-pack/wasm-opt-*/bin/wasm-opt "$HOME"/Library/Caches/.wasm-pack/wasm-opt-*/bin/wasm-opt; do
		if [ -n "$c" ] && [ -x "$c" ]; then
			echo "$c"
			return
		fi
	done
	echo "wasm-opt not found (set WASM_OPT, or run a wasm-pack build with wasm-opt on once to cache it)" >&2
	exit 1
}

optimize() {
	"$(find_wasm_opt)" -O3 --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
		--enable-mutable-globals --enable-reference-types --enable-multivalue "$1" -o "$2"
}

if [ "${1:-}" = "--only" ]; then
	optimize "$2" "$3"
	exit
fi
out="${1:-site/src/app/pkg}"
wasm-pack build crates/bsr-web --target web --out-dir "../../$out" --release
optimize "$out/bsr_web_bg.wasm" "$out/bsr_web_bg.wasm"
ls -l "$out/bsr_web_bg.wasm"
