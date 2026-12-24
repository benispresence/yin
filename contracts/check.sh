#!/usr/bin/env bash
# Compiles Yin's contracts and compares them with the code that genesis deploys.
# With --write, it puts the code there instead.
# Needs solc 0.8.26: set SOLC to its path if it is not on the PATH.
set -euo pipefail
cd "$(dirname "$0")"
for pair in YinStaking:STAKING YinTimeStaking:TIME_STAKING; do
    contract=${pair%:*}
    built=$("${SOLC:-solc}" --optimize --optimize-runs 200 --evm-version cancun --metadata-hash none \
        --no-cbor-metadata --bin-runtime "$contract.sol" 2>/dev/null | tail -n 1)
    [ -n "$built" ] || { echo "$contract.sol does not compile"; exit 1; }
    CODE=$built python3 - "${pair#*:}" "$contract.sol" "${1:-}" <<'P'
import os, re, sys
name, contract, mode = sys.argv[1:]
path = "../src/predeploys.rs"
text, built = open(path).read(), os.environ["CODE"]
found = re.search(r"(?s)(pub const " + name + r": &str =\n    concat!\(\n)(.*?)(    \);\n)", text)
if mode == "--write":
    lines = "".join(f'        "{built[i:i + 100]}",\n' for i in range(0, len(built), 100))
    open(path, "w").write(text[:found.start(2)] + lines + text[found.end(2):])
elif "".join(re.findall(r'"([0-9a-f]*)"', found[2])) != built:
    sys.exit(f"src/predeploys.rs does not match {contract}: run contracts/check.sh --write")
print(f"ok: {len(built)} hexadecimal digits of {contract}")
P
done
