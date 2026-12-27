#!/usr/bin/env bash
# Proves Yin with an unpacked Rattle toolchain, on x86-64 Linux with Python 3.11:
#   RATTLE=/path/to/rattle-x86_64-linux scripts/prove.sh [node|wallet] [FOLDER]
# For the node, it proves that all of it has no undefined behaviour, that the
# functions in verified/ meet their contracts, and the theorems about them. That
# takes about 10 minutes and 4 GB of memory. For the wallet, it proves that its
# program has no undefined behaviour. FOLDER (default build/prove/node or
# build/prove/wallet) gets the work.
set -euo pipefail
what=node
case ${1:-} in node | wallet) what=$1 && shift ;; esac
root=$(cd "$(dirname "$0")/.." && pwd)
rattle=${RATTLE:?set RATTLE to the folder of the Rattle toolchain}
work=${1:-$root/build/prove/$what}
"$root/scripts/sync-verified.sh" --check
rm -rf "$work/src" "$work/wiki" "$work/specs" "$work/proofs"
mkdir -p "$work"
cp -R "$root/src" "$root/wiki" "$root/verified/specs" "$root/verified/proofs" "$work/"
rm "$work/src/tests.rs" "$work/src/chain_tests.rs" "$work/src/time_tests.rs" "$work/src/exchange_tests.rs" "$work/src/meme_tests.rs" "$work/src/conformance.rs" "$work/src/wiki_tests.rs"
if [ "$what" = wallet ]; then
    # The prover wants a crate's files in one folder. Only what the wallet names
    # is a part of it.
    mv "$work/src/wallet.rs" "$work/src/shared_wallet.rs"
    cp "$root"/wallet/src/*.rs "$work/src/"
    mv "$work/src/shared_wallet.rs" "$work/src/wallet.rs"
    rm -r "$work/src/lib.rs" "$work/src/ui" "$work/src/evm" "$work/specs" "$work/proofs"
else
    # The functions with their contracts instead of the copies without them.
    for f in "$root"/verified/*.rt; do
        rm "$work/src/$(basename "$f" .rt).rs"
        cp "$f" "$work/src/"
    done
fi
python3 - "$work/src" <<'P'
import pathlib, re, sys
src = pathlib.Path(sys.argv[1])
main = src / "main.rs"
text = main.read_text()
# No tests, since those read files.
text = re.sub(r'#\[cfg\((test|feature = "ethereum")\)\]\nmod \w+;\n', "", text)
text = re.sub(r' *#\[cfg\(feature = "ethereum"\)\]\n *"statetest".*\n', "", text)
text = re.sub(r'#\[path = "[^"]*"\]\n', "", text)
main.write_text(text)
# The proof kit takes source files only, so other files go into the source as
# text or as bytes, which is what include_str! and include_bytes! do.
def inline(folder):
    def put(m):
        given = (folder / m[1]).read_text()
        assert '"####' not in given and "\r" not in given
        return 'r####"' + given + '"####'
    return put
def inline_bytes(folder):
    return lambda m: 'b"' + "".join("\\x%02x" % b for b in (folder / m[1]).read_bytes()) + '"'
for f in [*src.rglob("*.rs"), *src.rglob("*.rt")]:
    text = f.read_text()
    new = re.sub(r'include_str!\("([^"]*)"\)', inline(f.parent), text)
    new = re.sub(r'include_bytes!\("([^"]*)"\)', inline_bytes(f.parent), new)
    if new != text:
        f.write_text(new)
P
echo '{"name": "yin", "version": "0.1.0", "crates": {"yin": {"path": ".", "deps": ["std"]}}}' >"$work/Rattle.json"
cd "$work"
PATH="$rattle:$PATH" cargo-rattle prove -j "${JOBS:-6}"
