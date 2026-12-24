#!/usr/bin/env bash
# rustc can't read Rattle's contracts, so src/ holds copies of the functions in
# verified/ without them. This writes the copies, or checks them with --check.
set -euo pipefail
cd "$(dirname "$0")/.."
strip() {
    python3 -c '
import re, sys
text = open(sys.argv[1]).read()
text = re.sub(r"(?m)^#\[total\]\n", "", text)
text = re.sub(r"(?m)^    ensures \{(.*\}|\n(        .*\n)*    \})\n", "", text)
sys.stdout.write(re.sub(r"\n\{\n", " {\n", text))' "$1"
}
for f in verified/*.rt; do
    copy=src/$(basename "$f" .rt).rs
    if [ "${1:-}" = --check ]; then
        strip "$f" | cmp -s - "$copy" || { echo "$copy differs from $f: run scripts/sync-verified.sh"; exit 1; }
    else
        strip "$f" >"$copy"
    fi
done
echo "ok: src/ has the functions that verified/ proves"
