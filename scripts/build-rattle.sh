#!/usr/bin/env bash
# Builds Yin with an unpacked Rattle toolchain, on x86-64 Linux:
#   RATTLE=/path/to/rattle-x86_64-linux scripts/build-rattle.sh [OUTPUT]
# It checks no proofs. See docs/RATTLE.md for where the toolchain comes from.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
rattle=${RATTLE:?set RATTLE to the folder of the Rattle toolchain}
output=${1:-$root/build/yin}
mkdir -p "$(dirname "$output")"
libraries=core,os,access,heap,global,alloc,std
built=()
for l in ${libraries//,/ }; do built+=("$l=$rattle/std/$l.rti"); done
"$rattle/rattle" build --unproved -O3 --crate-name yin --edition yin/2024 --output "$output" \
    --library-crates "$libraries" "${built[@]}" "yin=$root/src/main.rs,core,std"
echo "built $output"
