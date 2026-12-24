#!/usr/bin/env bash
# Proves Yin with an unpacked Rattle toolchain, on x86-64 Linux with Python 3.11:
#   RATTLE=/path/to/rattle-x86_64-linux scripts/prove.sh [FOLDER]
# It proves that the whole node has no undefined behaviour, that the functions
# in verified/ meet their contracts, and the theorems about them. Takes about
# 10 minutes and 4 GB of memory. FOLDER (default build/prove) gets the work.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
rattle=${RATTLE:?set RATTLE to the folder of the Rattle toolchain}
work=${1:-$root/build/prove}
"$root/scripts/sync-verified.sh" --check
rm -rf "$work/src" "$work/specs" "$work/proofs"
mkdir -p "$work"
cp -R "$root/src" "$root/verified/specs" "$root/verified/proofs" "$work/"
# The functions with their contracts instead of the copies without them, and no
# tests, since those read files.
for f in "$root"/verified/*.rt; do
    rm "$work/src/$(basename "$f" .rt).rs"
    cp "$f" "$work/src/"
done
rm "$work/src/tests.rs" "$work/src/chain_tests.rs" "$work/src/conformance.rs"
python3 - "$work/src/main.rs" <<'P'
import re, sys
text = open(sys.argv[1]).read()
text = re.sub(r'#\[cfg\((test|feature = "ethereum")\)\]\nmod \w+;\n', "", text)
text = re.sub(r' *#\[cfg\(feature = "ethereum"\)\]\n *"statetest".*\n', "", text)
open(sys.argv[1], "w").write(text)
P
echo '{"name": "yin", "version": "0.1.0", "crates": {"yin": {"path": ".", "deps": ["std"]}}}' >"$work/Rattle.json"
cd "$work"
PATH="$rattle:$PATH" cargo-rattle prove -j "${JOBS:-6}"
