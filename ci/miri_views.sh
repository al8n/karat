#!/bin/bash
set -e

if [ -z "$1" ]; then
  echo "Error: TARGET is not provided (usage: ci/miri_views.sh <target> <tb|sb>)" >&2
  exit 1
fi

if [ -z "$2" ]; then
  echo "Error: MODEL is not provided (usage: ci/miri_views.sh <target> <tb|sb>)" >&2
  exit 1
fi

if [ "$#" -gt 2 ]; then
  echo "Error: unexpected extra arguments (usage: ci/miri_views.sh <target> <tb|sb>)" >&2
  exit 1
fi

TARGET=$1
MODEL=$2

case "$MODEL" in
  tb | sb) ;;
  *)
    echo "Error: MODEL must be 'tb' or 'sb', got '$MODEL'" >&2
    exit 1
    ;;
esac

rustup toolchain install nightly --component miri
rustup override set nightly
cargo miri setup

export MIRIFLAGS="-Zmiri-strict-provenance -Zmiri-disable-isolation -Zmiri-symbolic-alignment-check"
if [ "$MODEL" = tb ]; then
  MIRIFLAGS="$MIRIFLAGS -Zmiri-tree-borrows"
fi
export RUSTFLAGS="--cfg test_all_tests"

cargo miri test --tests --target "$TARGET" --lib --features triomphe -- integer::arithmetic::tests::views::
