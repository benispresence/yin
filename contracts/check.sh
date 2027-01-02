#!/usr/bin/env bash
# Compiles Yin's contracts and compares them with the code that genesis deploys, and
# the one for new images with the code that src/meme.rs deploys.
# With --write, it puts the code there instead.
# Needs solc 0.8.26: set SOLC to its path if it is not on the PATH.
set -euo pipefail
cd "$(dirname "$0")"
while read -r file contract name where; do
    # Genesis needs the code of a contract, and a transaction the code that makes it.
    built=$("${SOLC:-solc}" --optimize --optimize-runs 200 --evm-version cancun --metadata-hash none \
        --no-cbor-metadata "$([ -n "$where" ] && echo --bin || echo --bin-runtime)" "$file" 2>/dev/null |
        awk -v want="======= $file:$contract =======" '$0 == want { on = 1 } on && /^[0-9a-f]+$/ { print; on = 0 }')
    [ -n "$built" ] || { echo "$contract in $file does not compile"; exit 1; }
    CODE=$built python3 - "$name" "$contract" "../src/${where:-predeploys.rs}" "${1:-}" <<'P'
import os, re, sys
name, contract, path, mode = sys.argv[1:]
text, built = open(path).read(), os.environ["CODE"]
found = re.search(r"(?s)(pub const " + name + r": &str =\n    concat!\(\n)(.*?)(    \);\n)", text)
if mode == "--write":
    lines = "".join(f'        "{built[i:i + 100]}",\n' for i in range(0, len(built), 100))
    open(path, "w").write(text[:found.start(2)] + lines + text[found.end(2):])
elif "".join(re.findall(r'"([0-9a-f]*)"', found[2])) != built:
    sys.exit(f"{path[3:]} does not match {contract}: run contracts/check.sh --write")
print(f"ok: {len(built)} hexadecimal digits of {contract}")
P
done <<'LIST'
YinValidating.sol YinValidating STAKING
YinStake.sol YinStake STAKES
exchange/YinBurn.sol YinBurn BURN
exchange/WrappedYin.sol WrappedYin WYIN
exchange/Symmetrical.sol SymmetricalFactory SYMMETRICAL
exchange/Asymmetrical.sol AsymmetricalFactory ASYMMETRICAL
exchange/Router.sol YinRouter ROUTER
exchange/Positions.sol YinPositions POSITIONS
exchange/Quoter.sol YinQuoter QUOTER
meme/YinMeme.sol YinMeme MEME
meme/YinImages.sol YinImages IMAGES
nft/YinNames.sol YinNames NAMES
nft/YinCollections.sol YinCollections COLLECTIONS
nft/YinCollections.sol YinCollection COLLECTION
nft/YinMarket.sol YinMarket MARKET
nft/YinProfiles.sol YinProfiles PROFILES
meme/YinNewImages.sol YinNewImages NEW_IMAGES_CODE meme.rs
LIST
