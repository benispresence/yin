#!/usr/bin/env bash
# Compiles YinStaking.sol and compares it with the code that genesis deploys.
# Needs solc 0.8.26: set SOLC to its path if it is not on the PATH.
set -euo pipefail
cd "$(dirname "$0")"
built=$("${SOLC:-solc}" --optimize --optimize-runs 200 --evm-version cancun --metadata-hash none --no-cbor-metadata \
    --bin-runtime YinStaking.sol 2>/dev/null | tail -n 1)
inside=$(sed -n '/^pub const STAKING/,/);/p' ../src/predeploys.rs | grep -o '"[0-9a-f]*"' | tr -d '"\n')
[ -n "$built" ] && [ "$built" = "$inside" ] || { echo "src/predeploys.rs does not match YinStaking.sol"; exit 1; }
echo "ok: ${#built} hexadecimal digits match"
