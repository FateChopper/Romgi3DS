#!/usr/bin/env bash
# Usage: review/run-host-tests.sh TEST_BINARY [rust test flags and filters ...]
# Or wrap a command, e.g. ../review/run-host-tests.sh cargo test --offline
set -euo pipefail
if (( $# == 0 )); then
    echo "Usage: $0 COMMAND [ARGS...]" >&2
    exit 2
fi
parent=$(cd -- "${TMPDIR:-$(dirname -- "$0")}" && pwd -P)
private=$(mktemp -d -- "$parent/romgi-host.XXXXXXXXXX")
trap 'rm -rf -- "$private"' EXIT
export TMPDIR="$private"
"$@"
