#!/bin/bash

set -ex

# The builds of numo's tests fill a standard runner when they keep incremental caches, full debug
# info, or four unthrottled test-binary rustc jobs at once, so build without the caches, cap
# parallel rustc jobs at two, and keep only the file and line tables that reports need.
export CARGO_INCREMENTAL=0
export CARGO_BUILD_JOBS=2
export CARGO_PROFILE_DEV_DEBUG=line-tables-only
export CARGO_PROFILE_TEST_DEBUG=line-tables-only

usage() {
  echo "usage: ci/sanitizer.sh <address|leak|memory|thread>" >&2
  exit 2
}

[ "$#" -eq 1 ] || usage

case "$1" in
  # Address sanitizer instruments every module in LLVM, which exhausts the runner's memory and swap
  # on unoptimized builds of `--cfg all_tests`; optimization level 1 keeps debug assertions,
  # overflow checks, and sanitizer checks within the runner's memory budget.
  address)
    export ASAN_OPTIONS="detect_odr_violation=0 detect_leaks=0"
    export CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_TEST_OPT_LEVEL=1

    RUSTFLAGS="-Z sanitizer=address --cfg all_tests" \
    cargo test --tests --target x86_64-unknown-linux-gnu --all-features
    ;;

  leak)
    export ASAN_OPTIONS="detect_odr_violation=0 detect_leaks=0"

    RUSTFLAGS="-Z sanitizer=leak --cfg all_tests" \
    cargo test --tests --target x86_64-unknown-linux-gnu --all-features
    ;;

  # The memory and thread sanitizers build the standard library too, and run on optimized code: built
  # without optimization, the memory sanitizer's build of the long exhaustive arithmetic tests uses
  # ever more stack as they run, and exhausts even a 64 MiB thread stack. Optimization level 1 keeps
  # the debug assertions and the overflow checks of the test profile.
  memory | thread)
    export CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_TEST_OPT_LEVEL=1

    RUSTFLAGS="-Z sanitizer=$1 --cfg all_tests" \
    cargo -Zbuild-std test --tests --target x86_64-unknown-linux-gnu --all-features
    ;;

  *)
    usage
    ;;
esac
