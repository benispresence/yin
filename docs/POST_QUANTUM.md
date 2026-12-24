# Post-quantum cryptography

## What was taken from Ethereum

| Part | Source | In Yin |
|---|---|---|
| leanSPHINCS | go-ethereum `crypto/leansphincs`, master at 1f7f30ac (December 23, 2026) | `src/crypto/leansphincs.rs`, a port. It makes the same signature as geth, byte for byte, on geth's known answer, and agrees with geth's other vectors |
| Frame transactions | EIP-8141, and geth's branch `hegota-devnet-0` (PR #36378) | `src/evm/frames.rs`, `src/tx.rs` |
| Turning ECDSA off | EIP-7851 and EIP-8151 | `src/evm/mod.rs`, `src/evm/precompiles.rs` |
| Finality | 3SF-mini from leanSpec at 657c740f | `src/stake.rs` |

All of these are drafts on Ethereum's side, and none is live on its main network. Geth's branch was behind the EIP's
text in December 2026. Where they differ, Yin follows the text, which also matches the scheme in geth's master.

Not taken: leanSig with its aggregation proofs, which Ethereum plans for validators. It needs a zero-knowledge virtual
machine. Yin's validators sign with leanSPHINCS instead, which needs no aggregation but limits their number.

Differences from the EIP: there is no state gas (EIP-8037), so state gas limits must be zero, and creating an account
with a frame's value costs 25,000 gas. The set-delegate and vouch operations are refused. The pool only takes frame
transactions of accounts that use the default code; blocks may hold any valid one.

## What is safe from a quantum computer

| | Safe |
|---|---|
| Validators' blocks and votes | Yes, always leanSPHINCS |
| Accounts that moved to a leanSPHINCS key | Yes. ECDSA transactions, EIP-7702 authorizations and `ecrecover` all stop working for them |
| Proof of work and hashes | Yes, in practice. Grover's algorithm gives only a limited speedup |
| Accounts with an ECDSA key, so all of MetaMask, Ledger and Trezor | **No**, as on Ethereum. After its first transaction, an account's public key is known |
| Contracts that use `ecrecover`, P-256 or BN254 proofs | **No** |

A frame transaction with a leanSPHINCS signature is about 7 KB and costs about 345,000 gas, against 21,000 for a plain
transfer.

## Keys

A leanSPHINCS key is only safe for a limited number of signatures: 130,687 for an account's key and 33,981,680 for a
validator's. The key file counts them, and is written before each signature is given out. Two copies in use would lose
count, and so would a restored backup. For a new account from a backup, move to a new key.
