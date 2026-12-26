#!/usr/bin/env bash
# Tests the exchange's contracts with random amounts. Needs Foundry and solc 0.8.26.
set -euo pipefail
cd "$(dirname "$0")"
"${FORGE:-forge}" test "$@"
