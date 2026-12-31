#!/bin/bash
# Everything that can be tried of wts on a Mac, and one report of it: bash test/tools/mac.sh [--setup] [--no-safari]
#   --setup      fetches what is missing into this folder: Binaryen, TypeScript (npm install); and the Rust that link-rust asks for (rustup)
#   --no-safari  leaves Safari out (else a window of it opens and is left open)
# Without --setup nothing is fetched but the crates of the compiler, by cargo. The report is mac-report.txt, with the home folder written as ~.
cd "$(dirname "$0")/../.." || exit 1
BINARYEN=version_134.a RUST=1.100.1
SETUP= SAFARI=1
for a in "$@"; do case "$a" in --setup) SETUP=1 ;; --no-safari) SAFARI= ;; *) echo "$a is not known here"; exit 2 ;; esac; done
LOGS=$(mktemp -d "${TMPDIR:-/tmp}/wts-mac.XXXXXX") REPORT="$PWD/mac-report.txt" FAILED=0
: > "$REPORT"
say() { printf '%s\n' "$*" | sed "s#$HOME#~#g" | tee -a "$REPORT"; }
title() { say ""; say "== $*"; }
has() { command -v "$1" > /dev/null 2>&1; }
# step <name> <log> <command ..>: runs it, says how long and how it ended; what it wrote is in the log, its end in the report where it failed
step() {
  local name="$1" log="$LOGS/$2.log" from=$SECONDS code; shift 2
  printf '%s ..\n' "$name"
  "$@" > "$log" 2>&1; code=$?
  if [ $code = 0 ]; then say "ok    $name ($((SECONDS - from)) s)"; else say "FAIL  $name ($((SECONDS - from)) s, exit $code)"; FAILED=$((FAILED + 1)); fi
  return $code
}
tail_of() { say "$(tail -n "${2:-25}" "$LOGS/$1.log" | sed 's/^/      /')"; }

title "The machine"
say "macOS $(sw_vers -productVersion 2>/dev/null || echo '?') ($(sw_vers -buildVersion 2>/dev/null)), $(uname -m), $(sysctl -n hw.ncpu 2>/dev/null) cores"
say "Safari $(defaults read /Applications/Safari.app/Contents/Info CFBundleShortVersionString 2>/dev/null || echo 'not found') ($(defaults read /Applications/Safari.app/Contents/Info CFBundleVersion 2>/dev/null))"
say "commit $(git log -1 --format='%h %s' 2>/dev/null)"

title "What is needed"
if [ -n "$SETUP" ]; then
  if ! has wasm-opt && [ ! -x ".toolchain/binaryen-$BINARYEN/bin/wasm-opt" ]; then
    case "$(uname -m)" in arm64) CPU=arm64 ;; *) CPU=x86_64 ;; esac
    mkdir -p .toolchain
    step "Binaryen $BINARYEN" binaryen bash -c "set -o pipefail; curl -fsSL https://github.com/WebAssembly/binaryen/releases/download/$BINARYEN/binaryen-$BINARYEN-$CPU-macos.tar.gz | tar xz -C .toolchain" || tail_of binaryen
  fi
  has npm && [ ! -d node_modules ] && { step "npm install" npm npm install --no-audit --no-fund || tail_of npm; }
  has rustup && { step "Rust $RUST with wasm32" rustup rustup toolchain install $RUST --profile minimal --target wasm32-unknown-unknown || tail_of rustup; }
fi
[ -d ".toolchain/binaryen-$BINARYEN/bin" ] && PATH="$PWD/.toolchain/binaryen-$BINARYEN/bin:$PATH"
MISSING=
for tool in node cargo wasm-opt wasm-merge; do
  if has $tool; then say "$tool: $($tool --version 2>&1 | head -1)"; else say "$tool: MISSING"; MISSING="$MISSING $tool"; fi
done
has bun && say "bun: $(bun --version)" || say "bun: not here (left out)"
# the compiler asks for Rust 1.100: the one that --setup fetched, whatever the default is
CARGO=cargo
if has rustup && rustup run $RUST cargo --version > /dev/null 2>&1; then CARGO="rustup run $RUST cargo"; say "Rust $RUST: here, the compiler is built with it"; else say "Rust $RUST: not here (the compiler is built with the default one, the tests of link-rust are left out)"; fi
[ -x node_modules/.bin/tsc ] && say "TypeScript: $(node_modules/.bin/tsc --version 2>&1)" || say "TypeScript: not here (the tests go without its check)"
if [ -n "$MISSING" ]; then
  say ""; say "Missing:$MISSING. Node 24 or later: https://nodejs.org. Rust: https://rustup.rs. The rest: bash test/tools/mac.sh --setup"
  exit 1
fi
if ! node -e 'process.exit(+process.versions.node.split(".")[0] >= 24 ? 0 : 1)'; then say ""; say "Node 24 or later is needed"; exit 1; fi
WASM_OPT="$(command -v wasm-opt)"; WASM_MERGE="$(command -v wasm-merge)"; export WASM_OPT WASM_MERGE

title "The compiler"
step "cargo build --release" build $CARGO build --release --manifest-path compiler/Cargo.toml || { tail_of build 40; say ""; say "Nothing can be tried without it."; exit 1; }
step "the first program" hello node examples/hello/run.mjs || tail_of hello

title "Node (V8)"
say "$(node test/tools/browser/probe.mjs 2>&1)"
step "the tests" node node --test 'test/*.test.mjs' || { say "$(sed -n '/failing tests/,$p' "$LOGS/node.log" | head -80)"; }
say "      $(grep -E '^(ℹ|#) (tests|pass|fail|skipped) ' "$LOGS/node.log" | sed -E 's/^(ℹ|#) //' | tr '\n' ' ')"

if has bun; then
  title "Bun (JavaScriptCore of its own version)"
  say "$(bun test/tools/browser/probe.mjs 2>&1)"
  TESTS=$(ls test/*.test.mjs | grep -v -e /lsp.test -e /debug.test | sed 's#^#./#')
  step "the tests, memory64 turned on" bun env GC_NOCHECK=1 BUN_JSC_useWasmMemory64=1 bun test --timeout 40000 $TESTS || say "$(grep -E '^\(fail\)|rror:' "$LOGS/bun.log" | head -60)"
  say "      $(grep -E '^ *[0-9]+ (pass|fail|skip)' "$LOGS/bun.log" | tr -s ' \n' ' ')"
fi

if [ -n "$SAFARI" ] && [ -d /Applications/Safari.app ]; then
  title "Safari (JavaScriptCore)"
  echo "A window of Safari opens: leave it in front until this ends (5 minutes at most)."
  step "the tests" safari node --no-warnings test/tools/browser.mjs safari
  say "$(head -c 40000 "$LOGS/safari.log")"
fi

title "The end"
[ $FAILED = 0 ] && say "Nothing failed." || say "$FAILED of the steps failed."
echo; echo "The report: $REPORT"; echo "All that was written: $LOGS"
exit $((FAILED > 0))
